/**
 * The shared holdings list: one publish, one notification, grouped by asset.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  clearHoldings,
  forgetHoldings,
  holdingsByAsset,
  loadHoldings,
  publishHoldings,
  subscribeHoldings,
  type Holding,
} from "../src/holdings.ts";

const NATIVE = "00".repeat(32);
const ASSET = "11".repeat(32);
const A = "aa".repeat(32);
const B = "bb".repeat(32);
const C = "cc".repeat(32);

function holding(commitment: string, amount: string, asset = NATIVE): Holding {
  return { commitment, asset, amount, nullifier: commitment, onChain: true };
}

test("publish replaces the list, drops duplicates and malformed rows", () => {
  clearHoldings();
  publishHoldings([
    holding(A, "10"),
    holding(A, "99"), // a second read of one note keeps the first
    { ...holding(B, "5"), nullifier: "not-hex" },
    holding(C, "7", ASSET),
  ]);
  assert.deepEqual(
    loadHoldings().map((entry) => entry.commitment),
    [A, C],
  );
});

test("listeners fire once per real change and stop on unsubscribe", () => {
  clearHoldings();
  const seen: number[] = [];
  const stop = subscribeHoldings((entries) => seen.push(entries.length));
  publishHoldings([holding(A, "1")]);
  publishHoldings([holding(A, "1")]); // identical: no second notification
  publishHoldings([holding(A, "1"), holding(B, "2")]);
  stop();
  publishHoldings([]);
  assert.deepEqual(seen, [1, 2]);
});

test("forget drops only the named notes", () => {
  clearHoldings();
  publishHoldings([holding(A, "1"), holding(B, "2")]);
  forgetHoldings([A]);
  assert.deepEqual(
    loadHoldings().map((entry) => entry.commitment),
    [B],
  );
});

test("holdings group by asset, richest note first", () => {
  clearHoldings();
  publishHoldings([
    holding(A, "2"),
    holding(B, "10"),
    holding(C, "4"),
    holding("dd".repeat(32), "3", ASSET),
  ]);
  const grouped = holdingsByAsset();
  assert.deepEqual(
    grouped.get(NATIVE)?.map((entry) => entry.amount),
    ["10", "4", "2"],
  );
  assert.deepEqual(
    grouped.get(ASSET)?.map((entry) => entry.commitment),
    ["dd".repeat(32)],
  );
});
