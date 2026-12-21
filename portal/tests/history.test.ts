/**
 * Activity history: strict entry decoding, ordering and the cap.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  appendHistory,
  clearHistory,
  loadHistory,
  MAX_ENTRIES,
  readEntry,
  record,
  saveHistory,
  type HistoryEntry,
  type HistoryStorage,
} from "../src/history.ts";

class MemoryStorage implements HistoryStorage {
  private data = new Map<string, string>();

  getItem(key: string): string | null {
    return this.data.get(key) ?? null;
  }

  setItem(key: string, value: string): void {
    this.data.set(key, value);
  }
}

const SEND: HistoryEntry = {
  kind: "send",
  at: 1_767_000_000_000,
  asset: "00".repeat(32),
  amount: "400",
  counterparty: "@bob",
  commitment: "ab".repeat(32),
  block: "cd".repeat(32),
  height: 3,
};

test("readEntry accepts every field and only the fields it declares", () => {
  assert.deepEqual(readEntry(SEND), SEND);
  assert.deepEqual(readEntry({ kind: "receive", at: 0, asset: "00".repeat(32), amount: "0" }), {
    kind: "receive",
    at: 0,
    asset: "00".repeat(32),
    amount: "0",
  });
});

test("readEntry rejects anything off-contract", () => {
  const bad = [
    null,
    [],
    { ...SEND, kind: "swap" },
    { ...SEND, at: -1 },
    { ...SEND, at: 1.5 },
    { ...SEND, asset: "zz" },
    { ...SEND, amount: "01" },
    { ...SEND, amount: "-1" },
    { ...SEND, height: -1 },
    { ...SEND, block: "abc" },
    { ...SEND, extra: true },
  ];
  for (const value of bad) assert.throws(() => readEntry(value), undefined, JSON.stringify(value));
});

test("history round-trips through storage", () => {
  const storage = new MemoryStorage();
  assert.deepEqual(loadHistory(storage), []);
  saveHistory([SEND], storage);
  assert.deepEqual(loadHistory(storage), [SEND]);
});

test("loadHistory tolerates corrupt storage and skips bad entries", () => {
  const storage = new MemoryStorage();
  storage.setItem("drypt.history.v1", "{");
  assert.deepEqual(loadHistory(storage), []);

  storage.setItem("drypt.history.v1", JSON.stringify([SEND, { kind: "send" }, 7]));
  assert.deepEqual(loadHistory(storage), [SEND]);
});

test("record puts the newest first and enforces the cap", () => {
  let entries: HistoryEntry[] = [];
  for (let i = 0; i < MAX_ENTRIES + 3; i += 1) entries = record(entries, { ...SEND, at: i });
  assert.equal(entries.length, MAX_ENTRIES);
  assert.equal(entries[0].at, MAX_ENTRIES + 2);
  assert.equal(entries[MAX_ENTRIES - 1].at, 3);
});

test("clearHistory empties the list", () => {
  assert.deepEqual(clearHistory(), []);
});

test("appendHistory adds a mint to the stored ledger, newest first", () => {
  const storage = new MemoryStorage();
  saveHistory([SEND], storage);
  const mint: HistoryEntry = {
    kind: "mint",
    at: SEND.at + 1,
    asset: "11".repeat(32),
    amount: "1000000",
  };
  appendHistory(mint, storage);
  appendHistory({ ...mint, at: SEND.at + 2, amount: "2000000" }, storage);
  assert.deepEqual(loadHistory(storage), [
    { ...mint, at: SEND.at + 2, amount: "2000000" },
    mint,
    SEND,
  ]);
});
