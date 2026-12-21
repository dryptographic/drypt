/**
 * The dryp wave without a browser: series math, the adapters that turn chain,
 * supply, wallet and pool data into marks, and the bounded sample stores.
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  clockLabel,
  dropletPath,
  extent,
  project,
  running,
  spanLabel,
  timed,
} from "../src/wave.ts";
import {
  PRICE_KEY,
  chainSeries,
  latestMinted,
  loadPriceSamples,
  priceOf,
  pricesOf,
  priceSeries,
  recordPrices,
  supplySeries,
  walletSeries,
  type PriceSample,
} from "../src/wave-data.ts";
import type { HistoryEntry } from "../src/history.ts";
import type { AmmPoolView } from "../src/sandbox.ts";
import type { AssetSeries, BlockWindow } from "../src/wire.ts";

test("timed drops untimed points, sorts, and keeps finite values", () => {
  const points = [
    { at: 2_000, value: 2 },
    { at: null, value: 9 },
    { at: 1_000, value: 1 },
    { at: Number.NaN, value: 4 },
    { at: 3_000, value: Number.POSITIVE_INFINITY },
  ];
  assert.deepEqual(
    timed(points).map((point) => point.value),
    [1, 2],
  );
});

test("running sums a delta series", () => {
  assert.deepEqual(running([2, -1, 5]), [2, 1, 6]);
  assert.deepEqual(running([]), []);
});

test("extent handles empty, flat and mixed series", () => {
  assert.deepEqual(extent([]), { min: 0, max: 0 });
  assert.deepEqual(extent([4]), { min: 4, max: 4 });
  assert.deepEqual(extent([3, -2, 8]), { min: -2, max: 8 });
});

test("project maps a value and centres a degenerate domain", () => {
  assert.equal(project(5, [0, 10], [0, 100]), 50);
  assert.equal(project(0, [5, 5], [10, 20]), 15);
});

test("a droplet is a closed teardrop that grows with its radius", () => {
  const small = dropletPath(2);
  const large = dropletPath(6);
  assert.match(small, /^M0 -2 /);
  assert.ok(small.endsWith("Z"));
  assert.notEqual(small, large);
});

test("durations and clocks are short and UTC", () => {
  assert.equal(spanLabel(0, 42_000), "42s");
  assert.equal(spanLabel(0, 12 * 60_000), "12m");
  assert.equal(spanLabel(0, 3 * 3_600_000), "3h");
  assert.equal(spanLabel(0, 2 * 86_400_000), "2d");
  assert.equal(clockLabel(Date.UTC(2026, 11, 14, 9, 5)), "09:05");
});

const window: BlockWindow = {
  from: 1,
  tip: 3,
  blocks: [
    { height: 1, id: "aa", notes: 2, nullifiers: 0, observed_at: 1_000 },
    { height: 2, id: "bb", notes: 1, nullifiers: 3, observed_at: 2_000 },
    { height: 3, id: "cc", notes: 9, nullifiers: 9, observed_at: null },
  ],
};

test("chainSeries builds a net waterline and an activity series, dropping untimed blocks", () => {
  const { flow, activity } = chainSeries(window);
  assert.deepEqual(
    flow.map((point) => point.value),
    [2, 0],
  );
  assert.deepEqual(
    activity.map((point) => point.value),
    [2, 4],
  );
  assert.equal(flow.length, 2, "the untimed block is not placed at a guessed time");
  assert.equal(flow[1].label, "block 2");
});

const series: AssetSeries = {
  id: "ab".repeat(32),
  symbol: "SOLR",
  decimals: 6,
  points: [
    { height: 0, observed_at: null, minted: "0" },
    { height: 1, observed_at: 1_000, minted: "250" },
    { height: 2, observed_at: 2_000, minted: "1000" },
  ],
};

test("supplySeries keeps the exact total beside the number", () => {
  const points = supplySeries(series);
  assert.equal(points.length, 3);
  assert.deepEqual(
    points.map((point) => point.value),
    [0, 250, 1_000],
  );
  assert.equal(points[2].exact, "1000 SOLR");
  assert.equal(latestMinted(series), "1000");
  assert.equal(latestMinted({ ...series, points: [] }), "0");
});

test("walletSeries filters one asset, orders by time and accumulates signs", () => {
  const entries: HistoryEntry[] = [
    { kind: "send", at: 2_000, asset: "aa", amount: "40" },
    { kind: "receive", at: 1_000, asset: "aa", amount: "100" },
    { kind: "mint", at: 3_000, asset: "bb", amount: "5" },
  ];
  const points = walletSeries(entries, "aa");
  assert.deepEqual(
    points.map((point) => point.value),
    [100, 60],
  );
  assert.equal(points[1].label, "send");
});

const pool: AmmPoolView = {
  pair: { a: "aa".repeat(32), b: "00".repeat(32) },
  pool: { a: "2000000", b: "1000000", shares: "0" },
};

test("priceOf reads a direct pool and prices both sides", () => {
  assert.equal(priceOf(pool, "aa".repeat(32)), 0.5);
  assert.equal(priceOf(pool, "00".repeat(32)), 2);
  const other = { ...pool, pair: { a: "bb".repeat(32), b: "cc".repeat(32) } };
  assert.equal(priceOf(other, "aa".repeat(32)), null);
  const empty = { ...pool, pool: { ...pool.pool, a: "0" } };
  assert.equal(priceOf(empty, "aa".repeat(32)), null);
  assert.equal(pricesOf([pool]).get("aa".repeat(32)), 0.5);
});

test("price samples keep one mark per change and read back per asset", () => {
  const at = 1_000;
  let samples: PriceSample[] = recordPrices([], new Map([["aa", 0.5]]), at);
  samples = recordPrices(samples, new Map([["aa", 0.5]]), at + 1);
  assert.equal(samples.length, 1, "an unchanged price is not a new mark");
  samples = recordPrices(samples, new Map([["aa", 0.75]]), at + 2);
  assert.equal(samples.length, 2);
  assert.deepEqual(
    priceSeries(samples, "aa").map((point) => point.value),
    [0.5, 0.75],
  );
});

test("corrupt price marks read as empty and are cleared", () => {
  const data = new Map([[PRICE_KEY, "{not json"]]);
  const storage = {
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => void data.set(key, value),
    removeItem: (key: string) => void data.delete(key),
  };
  assert.deepEqual(loadPriceSamples(storage), []);
  assert.equal(data.has(PRICE_KEY), false, "the bad key is cleared");
  // An absent key is not corruption: nothing to clear, no warning.
  assert.deepEqual(loadPriceSamples(storage), []);
});
