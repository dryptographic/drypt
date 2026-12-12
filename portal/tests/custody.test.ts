/**
 * Encrypted custody: legacy stores migrate into one sealed document, and a
 * legacy key is deleted only after the sealed write succeeded.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  LEGACY_KEYS,
  VAULT_KEY,
  custodyValue,
  flushCustody,
  installCustody,
  openCustody,
  readVaultRecord,
  releaseCustody,
  setCustodyValue,
  type CustodyCipher,
  type CustodyDocument,
  type CustodyStorage,
  type Slot,
} from "../src/custody.ts";

class MemoryStorage implements CustodyStorage {
  readonly data = new Map<string, string>();

  getItem(key: string): string | null {
    return this.data.get(key) ?? null;
  }

  setItem(key: string, value: string): void {
    this.data.set(key, value);
  }

  removeItem(key: string): void {
    this.data.delete(key);
  }
}

/** Stand-in for the ChaCha20 cipher: prefix-tagged, refuses another key. */
function cipher(key = "k1"): CustodyCipher {
  return {
    async seal(plaintext) {
      return `${key}:${plaintext}`;
    },
    async open(token) {
      const separator = token.indexOf(":");
      if (separator < 0 || token.slice(0, separator) !== key) return null;
      return token.slice(separator + 1);
    },
  };
}

const LEGACY: Record<Slot, string> = {
  notes: JSON.stringify([{ commitment: "ab".repeat(32), sealed: {} }]),
  issuers: JSON.stringify({ ["cd".repeat(32)]: "ef".repeat(32) }),
  minted: JSON.stringify([{ asset: "00".repeat(32) }]),
  tracked: JSON.stringify(["ab".repeat(32)]),
};

function seedLegacy(storage: MemoryStorage): void {
  for (const slot of Object.keys(LEGACY) as Slot[]) {
    storage.setItem(LEGACY_KEYS[slot], LEGACY[slot]);
  }
}

function empty(): CustodyDocument {
  return { version: 1, slots: {} };
}

test("legacy stores migrate into one sealed document", async () => {
  const storage = new MemoryStorage();
  seedLegacy(storage);

  installCustody(storage, cipher(), empty());
  await flushCustody();

  for (const slot of Object.keys(LEGACY) as Slot[]) {
    assert.equal(storage.getItem(LEGACY_KEYS[slot]), null, `${slot} legacy key removed`);
    assert.equal(custodyValue(slot), LEGACY[slot]);
  }
  assert.ok(readVaultRecord(storage), "the sealed record is written");

  releaseCustody();
  const reopened = await openCustody(storage, cipher());
  assert.deepEqual(reopened?.slots, LEGACY);
});

test("a failed sealed write keeps every legacy store", async () => {
  const storage = new MemoryStorage();
  seedLegacy(storage);
  const failing: CustodyCipher = {
    async seal() {
      throw new Error("quota exceeded");
    },
    async open() {
      return null;
    },
  };

  installCustody(storage, failing, empty());
  await flushCustody();

  assert.equal(readVaultRecord(storage), null);
  for (const slot of Object.keys(LEGACY) as Slot[]) {
    assert.equal(storage.getItem(LEGACY_KEYS[slot]), LEGACY[slot], `${slot} survived`);
  }
  releaseCustody();
});

test("a wrong key does not open the vault", async () => {
  const storage = new MemoryStorage();
  installCustody(storage, cipher("right"), empty());
  assert.equal(setCustodyValue("notes", "[]"), true);
  await flushCustody();
  releaseCustody();

  assert.equal(await openCustody(storage, cipher("wrong")), null);
  const reopened = await openCustody(storage, cipher("right"));
  assert.equal(reopened?.slots.notes, "[]");
});

test("an existing vault slot is not overwritten by a stale legacy key", async () => {
  const storage = new MemoryStorage();
  storage.setItem(LEGACY_KEYS.notes, "legacy");
  installCustody(storage, cipher(), { version: 1, slots: { notes: "vault" } });
  await flushCustody();
  assert.equal(custodyValue("notes"), "vault");
  // The stale key is left alone: deleting it would discard data the vault
  // never captured.
  assert.equal(storage.getItem(LEGACY_KEYS.notes), "legacy");
  releaseCustody();
});

test("without a vault the stores fall back to legacy storage", () => {
  releaseCustody();
  assert.equal(custodyValue("notes"), null);
  assert.equal(setCustodyValue("notes", "[]"), false);
});

test("a malformed vault record is ignored", async () => {
  const storage = new MemoryStorage();
  for (const raw of ["{", "null", '{"version":2,"token":"x"}', '{"version":1}']) {
    storage.setItem(VAULT_KEY, raw);
    assert.equal(readVaultRecord(storage), null, raw);
  }
});
