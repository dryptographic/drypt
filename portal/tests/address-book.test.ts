/**
 * Address book: strict contact decoding and the browser-side store.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  addContact,
  loadContacts,
  MAX_CONTACTS,
  readContact,
  removeContact,
  saveContacts,
  type Contact,
  type ContactStorage,
} from "../src/address-book.ts";

class MemoryStorage implements ContactStorage {
  private data = new Map<string, string>();

  getItem(key: string): string | null {
    return this.data.get(key) ?? null;
  }

  setItem(key: string, value: string): void {
    this.data.set(key, value);
  }
}

const ALICE: Contact = { label: "Alice", view_pk: "ab".repeat(32), spend_pk: "cd".repeat(32) };
const BOB: Contact = {
  label: "Bob",
  view_pk: "ef".repeat(32),
  spend_pk: "01".repeat(32),
  handle: "bob",
};

test("readContact canonicalizes keys and keeps an optional handle", () => {
  assert.deepEqual(readContact(ALICE), ALICE);
  assert.deepEqual(
    readContact({ ...BOB, view_pk: BOB.view_pk.toUpperCase(), label: "  Bob  " }),
    BOB,
  );
  assert.deepEqual(readContact({ ...ALICE, handle: "   " }), ALICE);
});

test("readContact rejects anything off-contract", () => {
  const bad = [
    null,
    [],
    { ...ALICE, label: "" },
    { ...ALICE, label: "x".repeat(65) },
    { ...ALICE, view_pk: "abc" },
    { ...ALICE, spend_pk: "zz" },
    { ...ALICE, spend_pk: 7 },
    { label: "Alice", view_pk: ALICE.view_pk },
    { ...ALICE, extra: 1 },
  ];
  for (const value of bad) assert.throws(() => readContact(value), undefined, JSON.stringify(value));
});

test("contacts round-trip through storage", () => {
  const storage = new MemoryStorage();
  assert.deepEqual(loadContacts(storage), []);
  saveContacts([ALICE, BOB], storage);
  assert.deepEqual(loadContacts(storage), [ALICE, BOB]);
});

test("loadContacts tolerates corrupt storage and skips bad entries", () => {
  const storage = new MemoryStorage();
  storage.setItem("drypt.addressbook.v1", "{");
  assert.deepEqual(loadContacts(storage), []);

  storage.setItem("drypt.addressbook.v1", "{}");
  assert.deepEqual(loadContacts(storage), []);

  storage.setItem(
    "drypt.addressbook.v1",
    JSON.stringify([ALICE, { label: "bad", view_pk: "zz", spend_pk: BOB.spend_pk }, "junk"]),
  );
  assert.deepEqual(loadContacts(storage), [ALICE]);
});

test("addContact replaces by address and keeps the newest first", () => {
  const renamed = { ...ALICE, label: "Alice (treasury)" };
  const contacts = addContact(addContact([], ALICE), BOB);
  assert.deepEqual(contacts, [BOB, ALICE]);
  assert.deepEqual(addContact(contacts, renamed), [renamed, BOB]);
});

test("addContact is capped", () => {
  let contacts: Contact[] = [];
  for (let i = 0; i < MAX_CONTACTS + 5; i += 1) {
    contacts = addContact(contacts, { ...ALICE, label: `c${i}`, view_pk: i.toString(16).padStart(2, "0").repeat(32) });
  }
  assert.equal(contacts.length, MAX_CONTACTS);
});

test("removeContact drops exactly one address", () => {
  assert.deepEqual(removeContact([ALICE, BOB], ALICE.view_pk, ALICE.spend_pk), [BOB]);
  assert.deepEqual(removeContact([ALICE, BOB], "ff".repeat(32), "ff".repeat(32)), [ALICE, BOB]);
});

test("saveContacts surfaces storage failures", () => {
  const full: ContactStorage = {
    getItem: () => null,
    setItem: () => {
      throw new Error("quota exceeded");
    },
  };
  assert.throws(() => saveContacts([ALICE], full), /quota exceeded/);
});
