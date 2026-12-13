/**
 * The activity ledger: registry resolution, unit formatting and dating.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  activityLine,
  assetInfo,
  counterpartyLabel,
  recentActivity,
  registryMap,
  relativeTime,
} from "../src/activity.ts";
import type { HistoryEntry } from "../src/history.ts";

const NATIVE = "00".repeat(32);
const SOLR = "ab".repeat(32);

const REGISTRY = registryMap([
  { id: NATIVE, symbol: "DRYPT", decimals: 0 },
  { id: SOLR, symbol: "SOLR", decimals: 6 },
]);

const SEND: HistoryEntry = {
  kind: "send",
  at: 1_767_000_000_000,
  asset: SOLR,
  amount: "1500000",
  counterparty: "@bob",
  height: 3,
};

test("registryMap keys ids lower-case and assetInfo falls back to a bounded label", () => {
  assert.deepEqual(assetInfo(SOLR.toUpperCase(), REGISTRY), { symbol: "SOLR", decimals: 6 });
  const unknown = assetInfo("cd".repeat(32), REGISTRY);
  assert.equal(unknown.decimals, 0);
  assert.equal(unknown.symbol, "CDCD…CDCD");
});

test("relativeTime is monotone and bounded", () => {
  const now = 1_767_000_000_000;
  assert.equal(relativeTime(now, now), "just now");
  assert.equal(relativeTime(now - 59_000, now), "just now");
  assert.equal(relativeTime(now - 12 * 60_000, now), "12 min ago");
  assert.equal(relativeTime(now - 3 * 3_600_000, now), "3 h ago");
  assert.equal(relativeTime(now - 2 * 86_400_000, now), "2 d ago");
  assert.equal(relativeTime(now - 10 * 86_400_000, now), "2025-12-19");
  // A clock that runs behind never produces a negative age.
  assert.equal(relativeTime(now + 5_000, now), "just now");
});

test("counterpartyLabel keeps handles and bounds long blobs", () => {
  assert.equal(counterpartyLabel("@alice"), "@alice");
  assert.equal(counterpartyLabel("short"), "short");
  const blob = "x".repeat(80);
  assert.equal(counterpartyLabel(blob), `${"x".repeat(10)}…${"x".repeat(6)}`);
});

test("activityLine formats in the asset's decimals with the kind's sign", () => {
  const line = activityLine(SEND, REGISTRY, 1_767_000_060_000);
  assert.equal(line.verb, "sent");
  assert.equal(line.sign, "−");
  assert.equal(line.amount, "1.5");
  assert.equal(line.unit, "SOLR");
  assert.equal(line.counterparty, "@bob");
  assert.equal(line.when, "1 min ago");
  assert.equal(line.height, 3);

  const receive: HistoryEntry = { kind: "receive", at: 0, asset: NATIVE, amount: "42" };
  const received = activityLine(receive, REGISTRY, 0);
  assert.equal(received.sign, "+");
  assert.equal(received.amount, "42");
  assert.equal(received.unit, "DRYPT");
  assert.equal(received.counterparty, null);
  assert.equal(received.height, null);

  const mint: HistoryEntry = { kind: "mint", at: 0, asset: NATIVE, amount: "7" };
  assert.equal(activityLine(mint, REGISTRY, 0).sign, "");
  assert.equal(activityLine(mint, REGISTRY, 0).verb, "minted");
});

test("recentActivity keeps history's newest-first order and honours the count", () => {
  const entries: HistoryEntry[] = Array.from({ length: 6 }, (_, index) => ({
    kind: index % 2 === 0 ? "send" : "receive",
    at: index * 1_000,
    asset: NATIVE,
    amount: String(index),
  }));
  const lines = recentActivity(entries, 3, REGISTRY, 10_000);
  assert.equal(lines.length, 3);
  assert.deepEqual(
    lines.map((line) => line.amount),
    ["0", "1", "2"],
  );
});
