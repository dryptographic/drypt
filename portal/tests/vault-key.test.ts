/**
 * The web vault's passphrase handling: token validation, recovery-kit parsing
 * and restore, and re-sealing under a new passphrase.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import { readVaultRecord, releaseCustody, VAULT_KEY } from "../src/custody.ts";
import {
  changePassphrase,
  readRecoveryKit,
  restoreRecoveryKit,
  webToken,
  type Kdf,
  type VaultPrimitives,
} from "../src/vault-key.ts";

function memory(): Storage & { entries: Map<string, string> } {
  const entries = new Map<string, string>();
  return {
    entries,
    get length() {
      return entries.size;
    },
    clear: () => entries.clear(),
    key: (index) => [...entries.keys()][index] ?? null,
    getItem: (key) => entries.get(key) ?? null,
    setItem: (key, value) => {
      entries.set(key, value);
    },
    removeItem: (key) => {
      entries.delete(key);
    },
  };
}

/** Deterministic stand-in for the wasm Argon2id + ChaCha20-Poly1305. */
const primitives: VaultPrimitives = {
  async deriveKey(passphrase, kdf) {
    return `key:${passphrase}:${kdf.salt}`;
  },
  async seal(key, nonce, plaintext) {
    return `sealed|${key}|${nonce}|${plaintext}`;
  },
  async open(key, nonce, sealed) {
    const parts = sealed.split("|");
    if (parts.length < 4 || parts[0] !== "sealed") return null;
    if (parts[1] !== key || parts[2] !== nonce) return null;
    return parts.slice(3).join("|");
  },
};

const KDF1: Kdf = { salt: "ab".repeat(16), m: 19_456, t: 2, p: 1 };

async function seededStorage(): Promise<Storage & { entries: Map<string, string> }> {
  const storage = memory();
  const key = await primitives.deriveKey("old passphrase here", KDF1);
  const plaintext = JSON.stringify({ version: 1, slots: { notes: "[]" } });
  const sealed = await primitives.seal(key, "00".repeat(12), plaintext);
  storage.setItem(
    VAULT_KEY,
    JSON.stringify({
      version: 1,
      schema: 2,
      token: JSON.stringify({ kdf: KDF1, nonce: "00".repeat(12), sealed }),
    }),
  );
  return storage;
}

test("a token with weakened KDF parameters is rejected", () => {
  const token = JSON.stringify({ kdf: { salt: "aa".repeat(16), m: 1024, t: 2, p: 1 }, nonce: "00", sealed: "11" });
  assert.equal(webToken(token), null, "low memory cost");
  const good = JSON.stringify({ kdf: KDF1, nonce: "00", sealed: "11" });
  assert.deepEqual(webToken(good), { kdf: KDF1, nonce: "00", sealed: "11" });
});

test("a recovery kit restores the vault record it carries", () => {
  const storage = memory();
  const kit = JSON.stringify({
    version: 1,
    kind: "drypt-recovery",
    vault: { version: 1, schema: 2, token: "tok" },
  });
  const record = restoreRecoveryKit(storage, kit);
  assert.deepEqual(record, { version: 1, schema: 2, token: "tok" });
  assert.deepEqual(readVaultRecord(storage), record);
  assert.throws(() => readRecoveryKit("not json"), /not a drypt recovery kit/);
  assert.throws(
    () => readRecoveryKit(JSON.stringify({ kind: "drypt-profile", vault: { version: 1, token: "x" } })),
    /not a drypt recovery kit/,
  );
  assert.throws(
    () => readRecoveryKit(JSON.stringify({ kind: "drypt-recovery", vault: { version: 1 } })),
    /no readable vault record/,
  );
});

test("a kit without a schema restores as schema 1", () => {
  const record = readRecoveryKit(
    JSON.stringify({ kind: "drypt-recovery", vault: { version: 1, token: "tok" } }),
  );
  assert.equal(record.schema, 1);
});

test("changing the passphrase re-seals the vault under a fresh salt", async () => {
  try {
    const storage = await seededStorage();
    await changePassphrase(storage, "old passphrase here", "new passphrase here", primitives);
    const record = readVaultRecord(storage);
    assert.ok(record, "a vault record is still stored");
    const token = webToken(record.token);
    assert.ok(token, "the token is readable");
    assert.notEqual(token.kdf.salt, KDF1.salt, "a fresh salt is used");
    const key = await primitives.deriveKey("new passphrase here", token.kdf);
    const opened = await primitives.open(key, token.nonce, token.sealed);
    assert.match(opened ?? "", /"notes":"\[\]"/, "the document survived the re-seal");
  } finally {
    releaseCustody();
  }
});

test("changing the passphrase refuses the wrong current one and short ones", async () => {
  try {
    const storage = await seededStorage();
    const before = readVaultRecord(storage)?.token;
    await assert.rejects(
      changePassphrase(storage, "wrong passphrase", "new passphrase here", primitives),
      /does not open the vault/,
    );
    assert.equal(readVaultRecord(storage)?.token, before, "a wrong passphrase changes nothing");
    await assert.rejects(
      changePassphrase(storage, "old passphrase here", "short", primitives),
      /at least 12 characters/,
    );
    assert.equal(readVaultRecord(storage)?.token, before, "a refused change leaves the vault alone");
  } finally {
    releaseCustody();
  }
});