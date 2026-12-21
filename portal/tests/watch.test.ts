/**
 * The watch-only account: strict decode, canonical keys, storage round-trip.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import { releaseCustody } from "../src/custody.ts";
import {
  STORE_KEY,
  clearWatchAccount,
  decodeWatchAccount,
  loadWatchAccount,
  saveWatchAccount,
  type WatchStorage,
} from "../src/watch.ts";

const ACCOUNT = {
  view_key: "ab".repeat(64),
  address: { view_pk: "cd".repeat(32), spend_pk: "ef".repeat(32) },
};

class Memory implements WatchStorage {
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

test("a watch account decodes strictly", () => {
  assert.deepEqual(decodeWatchAccount(ACCOUNT), ACCOUNT);
  // Uppercase hex is canonicalized, not rejected: one key has one spelling.
  assert.deepEqual(
    decodeWatchAccount({
      view_key: ACCOUNT.view_key.toUpperCase(),
      address: {
        view_pk: ACCOUNT.address.view_pk.toUpperCase(),
        spend_pk: ACCOUNT.address.spend_pk,
      },
    }),
    ACCOUNT,
  );
});

test("a malformed watch account is rejected", () => {
  const bad: unknown[] = [
    null,
    [],
    {},
    { view_key: ACCOUNT.view_key },
    { ...ACCOUNT, extra: 1 },
    { ...ACCOUNT, view_key: "zz" },
    { ...ACCOUNT, view_key: "ab".repeat(63) },
    { ...ACCOUNT, address: { view_pk: ACCOUNT.address.view_pk } },
    { ...ACCOUNT, address: { ...ACCOUNT.address, view_pk: "abc" } },
    { ...ACCOUNT, address: { ...ACCOUNT.address, extra: "00" } },
  ];
  for (const value of bad) {
    assert.throws(() => decodeWatchAccount(value), JSON.stringify(value));
  }
});

test("a watch account round-trips through storage, and a tampered one is dropped", () => {
  releaseCustody();
  const storage = new Memory();
  saveWatchAccount(ACCOUNT, storage);
  assert.deepEqual(loadWatchAccount(storage), ACCOUNT);

  storage.setItem(STORE_KEY, JSON.stringify({ ...ACCOUNT, view_key: "00" }));
  assert.equal(loadWatchAccount(storage), null, "a short view key is dropped");

  storage.setItem(STORE_KEY, "{");
  assert.equal(loadWatchAccount(storage), null, "unreadable JSON is dropped");
});

test("clearing the watch account makes the next load stop watching", () => {
  releaseCustody();
  const storage = new Memory();
  saveWatchAccount(ACCOUNT, storage);
  clearWatchAccount(storage);
  assert.equal(loadWatchAccount(storage), null);
});

test("a corrupt watch account reads as none and is cleared", () => {
  releaseCustody();
  const storage = new Memory();
  storage.setItem(STORE_KEY, "{not json");
  assert.equal(loadWatchAccount(storage), null);
  assert.equal(storage.getItem(STORE_KEY), null, "the bad key is cleared");
});
