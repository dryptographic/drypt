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
  VAULT_SCHEMA,
  activeProfile,
  createAccount,
  createProfile,
  custodyValue,
  deleteProfile,
  flushCustody,
  installCustody,
  openCustody,
  profileNames,
  profileSlot,
  readVaultRecord,
  releaseCustody,
  setCustodyValue,
  switchProfile,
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
  marks: JSON.stringify({ ["ab".repeat(32)]: "bc".repeat(24) }),
  minted: JSON.stringify([{ asset: "00".repeat(32) }]),
  tracked: JSON.stringify(["ab".repeat(32)]),
  contacts: JSON.stringify([]),
  history: JSON.stringify([]),
  watch: JSON.stringify({
    view_key: "ab".repeat(64),
    address: { view_pk: "cd".repeat(32), spend_pk: "ef".repeat(32) },
  }),
  identity: JSON.stringify({ handle: "alice" }),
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

test("the record carries the schema, and a record without one reads as legacy", async () => {
  const storage = new MemoryStorage();
  installCustody(storage, cipher(), empty());
  await flushCustody();
  assert.equal(readVaultRecord(storage)?.schema, VAULT_SCHEMA);
  releaseCustody();

  // What a build before wallet identities wrote: no schema field at all.
  storage.setItem(VAULT_KEY, JSON.stringify({ version: 1, token: "k1:{}" }));
  assert.equal(readVaultRecord(storage)?.schema, 1, "a record without a schema is legacy");
});

test("a malformed vault record is ignored", async () => {
  const storage = new MemoryStorage();
  for (const raw of ["{", "null", '{"version":2,"token":"x"}', '{"version":1}']) {
    storage.setItem(VAULT_KEY, raw);
    assert.equal(readVaultRecord(storage), null, raw);
  }
});

/** Flushes, reopens and reinstalls the sealed document. */
async function reopen(storage: MemoryStorage): Promise<void> {
  await flushCustody();
  releaseCustody();
  const document = await openCustody(storage, cipher());
  assert.ok(document, "the sealed document opens with the same key");
  installCustody(storage, cipher(), document);
}

test("a fresh vault has one default profile", () => {
  installCustody(new MemoryStorage(), cipher(), empty());
  assert.equal(activeProfile(), "Main");
  assert.deepEqual(profileNames(), ["Main"]);
  releaseCustody();
});

test("each profile keeps its own slots across a reopen", async () => {
  const storage = new MemoryStorage();
  installCustody(storage, cipher(), empty());
  setCustodyValue("notes", "[main]");

  assert.ok(createProfile("Treasury"));
  assert.equal(activeProfile(), "Treasury");
  assert.equal(custodyValue("notes"), null);
  setCustodyValue("notes", "[treasury]");

  await reopen(storage);
  assert.equal(activeProfile(), "Treasury");
  assert.equal(custodyValue("notes"), "[treasury]");
  assert.deepEqual(profileNames(), ["Main", "Treasury"]);

  assert.ok(switchProfile("Main"));
  assert.equal(custodyValue("notes"), "[main]");

  await reopen(storage);
  assert.equal(activeProfile(), "Main");
  assert.equal(custodyValue("notes"), "[main]");
  releaseCustody();
});

test("createAccount generates a unique internal name and switches to it", () => {
  installCustody(new MemoryStorage(), cipher(), empty());
  assert.equal(createAccount(), "Account 2");
  assert.equal(activeProfile(), "Account 2");
  assert.equal(createAccount(), "Account 3");
  assert.equal(activeProfile(), "Account 3");
  assert.ok(switchProfile("Main"));
  assert.equal(createAccount(), "Account 4", "the counter never reuses a name");
  releaseCustody();
});

test("profileSlot reads the active and the inactive profiles alike", () => {
  installCustody(new MemoryStorage(), cipher(), empty());
  setCustodyValue("notes", "[main]");
  assert.ok(createProfile("Treasury"));
  setCustodyValue("notes", "[treasury]");
  assert.equal(profileSlot("Treasury", "notes"), "[treasury]");
  assert.equal(profileSlot("Main", "notes"), "[main]");
  assert.equal(profileSlot("Missing", "notes"), null);
  releaseCustody();
});

test("createProfile refuses duplicates and blank names", () => {
  installCustody(new MemoryStorage(), cipher(), empty());
  assert.equal(createProfile(""), false);
  assert.equal(createProfile("Main"), false);
  assert.equal(createProfile("x".repeat(33)), false);
  assert.ok(createProfile("Savings"));
  assert.equal(createProfile("Savings"), false);
  releaseCustody();
});

test("deleteProfile removes only non-active profiles", async () => {
  const storage = new MemoryStorage();
  installCustody(storage, cipher(), empty());
  assert.ok(createProfile("Old"));
  assert.equal(deleteProfile("Old"), false, "the active profile cannot be deleted");
  assert.ok(switchProfile("Main"));
  assert.equal(deleteProfile("Missing"), false);
  assert.ok(deleteProfile("Old"));
  assert.deepEqual(profileNames(), ["Main"]);
  await reopen(storage);
  assert.deepEqual(profileNames(), ["Main"]);
  releaseCustody();
});

test("the watch slot round-trips through the sealed document", async () => {
  const storage = new MemoryStorage();
  installCustody(storage, cipher(), empty());
  const account = JSON.stringify({
    view_key: "ab".repeat(64),
    address: { view_pk: "cd".repeat(32), spend_pk: "ef".repeat(32) },
  });
  assert.equal(setCustodyValue("watch", account), true);
  await reopen(storage);
  assert.equal(custodyValue("watch"), account);
  releaseCustody();
});

test("a vault written before the watch slot opens without it", async () => {
  const storage = new MemoryStorage();
  storage.setItem(
    VAULT_KEY,
    JSON.stringify({
      version: 1,
      token: `k1:${JSON.stringify({ version: 1, slots: { notes: "[]" } })}`,
    }),
  );
  const document = await openCustody(storage, cipher());
  assert.ok(document);
  assert.equal(document.slots.watch, undefined, "an older vault simply has no watch");
});

test("a vault written before profiles decodes as one profile", async () => {
  const storage = new MemoryStorage();
  storage.setItem(
    VAULT_KEY,
    JSON.stringify({
      version: 1,
      token: `k1:${JSON.stringify({ version: 1, slots: { notes: "[legacy]" } })}`,
    }),
  );
  const document = await openCustody(storage, cipher());
  assert.ok(document);
  assert.equal(document.active, undefined);
  installCustody(storage, cipher(), document);
  assert.equal(activeProfile(), "Main");
  assert.equal(custodyValue("notes"), "[legacy]");
  releaseCustody();
});
