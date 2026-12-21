/**
 * Series adapters for the dryp wave. Pure functions, so the shape of every
 * wave is testable without a browser; the storage helpers take a `Storage`
 * double for the same reason.
 *
 * Every adapter is honest about what it does not know: a block without an
 * observed-at time is dropped rather than placed at a guessed time, and a
 * minted total too large for a JS number keeps its exact string in the mark's
 * tooltip while the geometry uses the nearest finite number.
 */

import type { HistoryEntry } from "./history.ts";
import type { AmmPoolView } from "./sandbox.ts";
import type { AssetSeries, BlockWindow } from "./wire.ts";
import { running, type WavePoint } from "./wave.ts";

/** A pool price observed at a time, keyed by the asset it prices. */
export type PriceSample = { at: number; asset: string; price: number };

export type WaveStorage = Pick<Storage, "getItem" | "setItem"> & Partial<Pick<Storage, "removeItem">>;

export const PRICE_KEY = "drypt.wave.price.v1";
export const MAX_PRICE_SAMPLES = 512;

function isCount(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

function isHex(value: unknown): value is string {
  return typeof value === "string" && /^([0-9a-f]{2})+$/.test(value);
}

/**
 * The chain's two waves from a block window: net commitments (a waterline that
 * rises when notes outpace spends) and raw activity (a mark per block).
 */
export function chainSeries(window: BlockWindow): { flow: WavePoint[]; activity: WavePoint[] } {
  const timedBlocks = window.blocks.filter(
    (block): block is typeof block & { observed_at: number } => block.observed_at !== null,
  );
  const waterline = running(timedBlocks.map((block) => block.notes - block.nullifiers));
  const flow: WavePoint[] = [];
  const activity: WavePoint[] = [];
  timedBlocks.forEach((block, index) => {
    const weight = block.notes + block.nullifiers;
    flow.push({
      at: block.observed_at,
      value: waterline[index],
      weight,
      label: `block ${block.height}`,
      exact: `${block.notes} note${block.notes === 1 ? "" : "s"} in · ${block.nullifiers} nullifier${
        block.nullifiers === 1 ? "" : "s"
      } out`,
    });
    activity.push({
      at: block.observed_at,
      value: weight,
      weight,
      label: `block ${block.height}`,
      exact: `${weight} commitment${weight === 1 ? "" : "s"}`,
    });
  });
  return { flow, activity };
}

/** The nearest finite double for a decimal string; the string stays exact. */
function finite(raw: string): number {
  const value = Number(raw);
  return Number.isFinite(value) ? value : Number.MAX_VALUE;
}

/** One asset's minted-supply waterline from the node's series. */
export function supplySeries(series: AssetSeries): WavePoint[] {
  return series.points.map((point) => ({
    at: point.observed_at,
    value: finite(point.minted),
    exact: `${point.minted} ${series.symbol}`,
    label: point.height === 0 ? "genesis" : `block ${point.height}`,
  }));
}

/** The latest minted total as the node wrote it. */
export function latestMinted(series: AssetSeries): string {
  const last = series.points[series.points.length - 1];
  return last ? last.minted : "0";
}

/**
 * This wallet's net flow in one asset, from the local activity ledger.
 * Amounts are base units; only the geometry is a number, the mark keeps the
 * exact amount it was built from.
 */
export function walletSeries(entries: HistoryEntry[], asset: string): WavePoint[] {
  const relevant = entries
    .filter((entry) => entry.asset === asset)
    .sort((a, b) => a.at - b.at);
  let net = 0;
  return relevant.map((entry) => {
    const amount = Number(entry.amount);
    const signed = entry.kind === "send" ? -amount : amount;
    net += Number.isFinite(signed) ? signed : 0;
    return {
      at: entry.at,
      value: net,
      weight: Math.log10(1 + Math.abs(Number.isFinite(amount) ? amount : 0)),
      label: entry.kind,
      exact: entry.amount,
    };
  });
}

/** The native units per one unit of `asset`, from its direct pool. */
export function priceOf(pool: AmmPoolView, asset: string): number | null {
  const isA = pool.pair.a === asset;
  const isB = pool.pair.b === asset;
  if (!isA && !isB) return null;
  const assetReserve = BigInt(isA ? pool.pool.a : pool.pool.b);
  const nativeReserve = BigInt(isA ? pool.pool.b : pool.pool.a);
  if (assetReserve === 0n) return null;
  return Number((nativeReserve * 1_000_000n) / assetReserve) / 1_000_000;
}

/** Every direct-to-native price in `pools`, keyed by asset. */
export function pricesOf(pools: AmmPoolView[]): Map<string, number> {
  const prices = new Map<string, number>();
  for (const pool of pools) {
    for (const asset of [pool.pair.a, pool.pair.b]) {
      const price = priceOf(pool, asset);
      if (price !== null) prices.set(asset, price);
    }
  }
  return prices;
}

export function readPriceSamples(value: unknown): PriceSample[] {
  if (!Array.isArray(value)) return [];
  const samples: PriceSample[] = [];
  for (const entry of value) {
    if (typeof entry !== "object" || entry === null) continue;
    const record = entry as Record<string, unknown>;
    if (
      isCount(record.at) &&
      isHex(record.asset) &&
      typeof record.price === "number" &&
      Number.isFinite(record.price) &&
      record.price >= 0
    ) {
      samples.push({ at: record.at, asset: record.asset, price: record.price });
    }
  }
  return samples.slice(-MAX_PRICE_SAMPLES);
}

/**
 * Reads the recorded price marks. An absent or unreadable key means "no
 * marks"; a present-but-unparseable one means corruption, which is surfaced
 * once and cleared so it cannot silently pass as history forever.
 */
export function loadPriceSamples(storage: WaveStorage = localStorage): PriceSample[] {
  let raw: string | null;
  try {
    raw = storage.getItem(PRICE_KEY);
  } catch {
    return [];
  }
  if (raw === null) return [];
  try {
    return readPriceSamples(JSON.parse(raw));
  } catch {
    console.warn(`${PRICE_KEY} held invalid JSON; cleared it`);
    storage.removeItem?.(PRICE_KEY);
    return [];
  }
}

export function savePriceSamples(
  samples: PriceSample[],
  storage: WaveStorage = localStorage,
): void {
  storage.setItem(PRICE_KEY, JSON.stringify(samples.slice(-MAX_PRICE_SAMPLES)));
}

/** Records one round of pool prices; a repeated price is not a new mark. */
export function recordPrices(
  samples: PriceSample[],
  prices: Map<string, number>,
  at: number,
): PriceSample[] {
  const latest = new Map<string, number>();
  for (const sample of samples) latest.set(sample.asset, sample.price);
  const added: PriceSample[] = [];
  for (const [asset, price] of prices) {
    if (latest.get(asset) === price) continue;
    added.push({ at, asset, price });
  }
  return added.length === 0 ? samples : [...samples, ...added].slice(-MAX_PRICE_SAMPLES);
}

export function priceSeries(samples: PriceSample[], asset: string): WavePoint[] {
  return samples
    .filter((sample) => sample.asset === asset)
    .map((sample) => ({
      at: sample.at,
      value: sample.price,
      label: "pool price",
      exact: `${sample.price} drypt per unit`,
    }));
}
