/**
 * Public price sources for the dryp wave.
 *
 * drypt hides amounts, so a price is never read off a transfer: it is an
 * observation published by a venue - this node's pool, an oracle, an exchange
 * - and every observation carries its own timestamp and source. A quote is
 * only ever displayed with the venue that said it, and a feed that fails to
 * decode is reported rather than half-read.
 *
 * The feed is a same-origin JSON document (`feeds/prices.json` by default):
 *
 *     {
 *       "version": 1,
 *       "quotes": [
 *         {
 *           "asset": "<64 hex asset id>",
 *           "quote": "<64 hex asset id or a unit token like USD>",
 *           "price": "0.42",
 *           "at": 1766000000000,
 *           "source": "acme-oracle"
 *         }
 *       ]
 *     }
 *
 * `price` is a decimal string because a float literal would already have lost
 * precision before the decoder saw it. `at` is Unix milliseconds: the time the
 * venue says it observed the price, not the time this browser fetched it.
 */

import { count, exact, malformed, object, text } from "./json.ts";
import type { PriceSample } from "./wave-data.ts";
import type { WavePoint } from "./wave.ts";

/** One price observation, in `quote` units per one unit of `asset`. */
export type PriceQuote = {
  asset: string;
  quote: string;
  price: number;
  /** Unix milliseconds, as the venue observed it. */
  at: number;
  source: string;
};

export type FeedResult = {
  quotes: PriceQuote[];
  /** Why the feed could not be read, or null when it was absent or valid. */
  error: string | null;
};

/** One waterline: an asset priced in one unit, from every venue that saw it. */
export type PriceWave = {
  asset: string;
  quote: string;
  marks: WavePoint[];
};

const FEED_FIELDS = ["version", "quotes"] as const;
const QUOTE_FIELDS = ["asset", "quote", "price", "at", "source"] as const;
const ASSET_ID = /^[0-9a-f]{64}$/;
const UNIT = /^([0-9a-f]{64}|[A-Za-z0-9._-]{2,16})$/;
const DECIMAL = /^(0|[1-9][0-9]*)(\.[0-9]+)?$/;
const MAX_SOURCE = 64;

function assetId(value: unknown, path: string): string {
  const raw = text(value, path);
  if (!ASSET_ID.test(raw)) malformed(path, "a 64-character lowercase hex asset id");
  return raw;
}

function unit(value: unknown, path: string): string {
  const raw = text(value, path);
  if (!UNIT.test(raw)) malformed(path, "an asset id or a short unit token");
  return raw;
}

/** A non-negative decimal string, read as the nearest finite double. */
function decimal(value: unknown, path: string): number {
  const raw = text(value, path);
  if (!DECIMAL.test(raw)) malformed(path, "a non-negative decimal string");
  const parsed = Number(raw);
  if (!Number.isFinite(parsed)) malformed(path, "a finite decimal");
  return parsed;
}

/** Strictly decodes a feed document; any drift is an error, never a guess. */
export function decodePriceFeed(value: unknown): PriceQuote[] {
  const feed = object(value, "price feed");
  exact(feed, "price feed", FEED_FIELDS);
  if (count(feed.version, "price feed.version") !== 1) {
    malformed("price feed.version", "1");
  }
  if (!Array.isArray(feed.quotes)) malformed("price feed.quotes", "an array");
  return feed.quotes.map((raw, index) => {
    const path = `price feed.quotes[${index}]`;
    const quote = object(raw, path);
    exact(quote, path, QUOTE_FIELDS);
    const source = text(quote.source, `${path}.source`);
    if (source.trim() === "" || source.length > MAX_SOURCE) {
      malformed(`${path}.source`, `a non-empty label of at most ${MAX_SOURCE} characters`);
    }
    return {
      asset: assetId(quote.asset, `${path}.asset`),
      quote: unit(quote.quote, `${path}.quote`),
      price: decimal(quote.price, `${path}.price`),
      at: count(quote.at, `${path}.at`),
      source,
    };
  });
}

/**
 * Loads a feed. An absent feed is not an error - no venue has published one -
 * but a feed that is present and unreadable is reported so the market can say
 * so instead of silently showing nothing.
 */
export async function loadPriceFeed(
  url: string,
  fetcher: typeof fetch = fetch,
): Promise<FeedResult> {
  try {
    const response = await fetcher(url, { headers: { accept: "application/json" } });
    if (response.status === 404) return { quotes: [], error: null };
    if (!response.ok) {
      return { quotes: [], error: `Price feed answered ${response.status}.` };
    }
    return { quotes: decodePriceFeed(await response.json()), error: null };
  } catch (error) {
    return {
      quotes: [],
      error: error instanceof Error ? error.message : "unreadable price feed",
    };
  }
}

/** The newest quote per asset, unit and source. */
export function latestBySource(quotes: PriceQuote[]): PriceQuote[] {
  const latest = new Map<string, PriceQuote>();
  for (const quote of quotes) {
    const key = `${quote.asset}:${quote.quote}:${quote.source}`;
    const current = latest.get(key);
    if (!current || quote.at >= current.at) latest.set(key, quote);
  }
  return [...latest.values()].sort((a, b) => b.at - a.at);
}

/**
 * Every waterline the market can draw: pool samples in native units plus each
 * feed quote, grouped by (asset, unit) so two units are never mixed on one
 * line. Marks stay sorted by time; a group keeps the order it was first seen.
 */
export function quoteWaves(
  samples: PriceSample[],
  quotes: PriceQuote[],
  native: string,
): PriceWave[] {
  const groups = new Map<string, PriceWave>();
  const group = (asset: string, quote: string): PriceWave => {
    const key = `${asset}:${quote}`;
    const existing = groups.get(key);
    if (existing) return existing;
    const created: PriceWave = { asset, quote, marks: [] };
    groups.set(key, created);
    return created;
  };
  for (const sample of samples) {
    group(sample.asset, native).marks.push({
      at: sample.at,
      value: sample.price,
      label: "pool",
      exact: `${sample.price} per unit`,
    });
  }
  for (const quote of quotes) {
    group(quote.asset, quote.quote).marks.push({
      at: quote.at,
      value: quote.price,
      label: quote.source,
      exact: `${quote.price} per unit`,
    });
  }
  return [...groups.values()].map((wave) => ({
    ...wave,
    marks: wave.marks.sort((a, b) => (a.at ?? 0) - (b.at ?? 0)),
  }));
}
