/**
 * Public price sources: strict feed decoding, provenance-preserving grouping,
 * and the rule that an absent feed is silence while a broken one is reported.
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  decodePriceFeed,
  latestBySource,
  loadPriceFeed,
  quoteWaves,
  type PriceQuote,
} from "../src/prices.ts";
import type { PriceSample } from "../src/wave-data.ts";

const NATIVE = "00".repeat(32);
const ASSET = "ab".repeat(32);
const OTHER = "cd".repeat(32);

function feed(quotes: unknown[], version: unknown = 1): unknown {
  return { version, quotes };
}

function quote(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    asset: ASSET,
    quote: NATIVE,
    price: "2.5",
    at: 1_766_000_000_000,
    source: "acme-oracle",
    ...overrides,
  };
}

test("decodes a valid feed and keeps the decimal exact enough for display", () => {
  const quotes = decodePriceFeed(feed([quote(), quote({ quote: "USD", price: "0.42" })]));
  assert.equal(quotes.length, 2);
  assert.deepEqual(quotes[0], {
    asset: ASSET,
    quote: NATIVE,
    price: 2.5,
    at: 1_766_000_000_000,
    source: "acme-oracle",
  });
  assert.equal(quotes[1].quote, "USD");
  assert.equal(quotes[1].price, 0.42);
});

test("rejects drift instead of half-reading it", () => {
  assert.throws(() => decodePriceFeed(feed([quote({ extra: 1 })])), /Malformed/);
  assert.throws(() => decodePriceFeed(feed([quote({ asset: "ab" })])), /asset id/);
  assert.throws(() => decodePriceFeed(feed([quote({ price: 2.5 })])), /string/);
  assert.throws(() => decodePriceFeed(feed([quote({ price: "01.5" })])), /decimal/);
  assert.throws(() => decodePriceFeed(feed([quote({ at: -1 })])), /at/);
  assert.throws(() => decodePriceFeed(feed([quote({ source: "" })])), /source/);
  assert.throws(() => decodePriceFeed(feed([quote()], 2)), /version/);
  assert.throws(() => decodePriceFeed({ version: 1 }), /quotes/);
  assert.throws(() => decodePriceFeed({ version: 1, quotes: [], extra: true }), /exactly the fields/);
});

test("an absent feed is silence; a broken one is reported", async () => {
  const absent: typeof fetch = async () => new Response("not found", { status: 404 });
  assert.deepEqual(await loadPriceFeed("feeds/prices.json", absent), {
    quotes: [],
    error: null,
  });

  const broken: typeof fetch = async () =>
    new Response(JSON.stringify(feed([quote({ price: "nope" })])), { status: 200 });
  const result = await loadPriceFeed("feeds/prices.json", broken);
  assert.equal(result.quotes.length, 0);
  assert.match(result.error ?? "", /Malformed/);

  const failing: typeof fetch = async () => {
    throw new Error("offline");
  };
  assert.deepEqual(await loadPriceFeed("feeds/prices.json", failing), {
    quotes: [],
    error: "offline",
  });
});

test("the newest quote per source wins, and the newest source leads", () => {
  const quotes: PriceQuote[] = [
    { asset: ASSET, quote: NATIVE, price: 1, at: 10, source: "a" },
    { asset: ASSET, quote: NATIVE, price: 2, at: 20, source: "a" },
    { asset: ASSET, quote: NATIVE, price: 3, at: 15, source: "b" },
    { asset: OTHER, quote: NATIVE, price: 4, at: 5, source: "a" },
  ];
  const latest = latestBySource(quotes);
  assert.equal(latest.length, 3);
  assert.deepEqual(
    latest.map((entry) => `${entry.asset.slice(0, 2)}:${entry.source}:${entry.price}`),
    ["ab:a:2", "ab:b:3", "cd:a:4"],
  );
});

test("waves group by asset and unit, never mixing two units on one line", () => {
  const samples: PriceSample[] = [
    { at: 30, asset: ASSET, price: 2 },
    { at: 10, asset: ASSET, price: 1 },
  ];
  const quotes: PriceQuote[] = [
    { asset: ASSET, quote: NATIVE, price: 1.5, at: 20, source: "oracle" },
    { asset: ASSET, quote: "USD", price: 0.4, at: 25, source: "oracle" },
    { asset: OTHER, quote: "USD", price: 9, at: 5, source: "exchange" },
  ];
  const waves = quoteWaves(samples, quotes, NATIVE);
  const keyed = new Map(waves.map((wave) => [`${wave.asset.slice(0, 2)}:${wave.quote.slice(0, 2)}`, wave]));

  const native = keyed.get(`ab:00`);
  assert.ok(native);
  assert.deepEqual(
    native.marks.map((mark) => `${mark.at}:${mark.value}:${mark.label}`),
    ["10:1:pool", "20:1.5:oracle", "30:2:pool"],
  );

  const usd = keyed.get("ab:US");
  assert.ok(usd);
  assert.deepEqual(usd.marks.map((mark) => mark.value), [0.4]);

  const other = keyed.get("cd:US");
  assert.ok(other);
  assert.deepEqual(other.marks.map((mark) => mark.label), ["exchange"]);
});
