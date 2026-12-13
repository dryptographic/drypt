/**
 * The activity ledger: one readable line per history entry.
 *
 * History keeps asset ids and base-unit amounts, because that is what the
 * chain settles. A person reads symbols, decimals and dates. This module is
 * the whole translation - pure, so the Home screen only lays out what it is
 * given, and the registry is optional: an id the node has not answered for
 * still produces an honest, bounded label instead of a blank.
 */

import { formatUnits, shortHex } from "./format.ts";
import type { HistoryEntry, HistoryKind } from "./history.ts";

/** What a line needs to know about one asset. */
export type AssetInfo = { symbol: string; decimals: number };

/** A registry entry as the node's contract serves it. */
export type RegistryAsset = { id: string; symbol: string; decimals: number };

/** One history entry, resolved for display. */
export type ActivityLine = {
  kind: HistoryKind;
  /** The verb: received, sent, minted. */
  verb: string;
  /** "+" for money in, "−" for money out, empty for a mint (it creates). */
  sign: "+" | "−" | "";
  /** The amount in the asset's own decimals. */
  amount: string;
  /** The asset's symbol, or a bounded id when it is not registered. */
  unit: string;
  /** Where it went or came from, shortened; null when the entry names none. */
  counterparty: string | null;
  /** "just now", "12 min ago", "3 h ago", "2 d ago" or a date. */
  when: string;
  /** The block height that settled it, when it has one. */
  height: number | null;
};

const VERBS: Record<HistoryKind, { verb: string; sign: ActivityLine["sign"] }> = {
  receive: { verb: "received", sign: "+" },
  send: { verb: "sent", sign: "−" },
  mint: { verb: "minted", sign: "" },
};

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** The registry the node served, keyed by asset id. */
export function registryMap(assets: RegistryAsset[]): Map<string, AssetInfo> {
  const registry = new Map<string, AssetInfo>();
  for (const asset of assets) {
    registry.set(asset.id.toLowerCase(), { symbol: asset.symbol, decimals: asset.decimals });
  }
  return registry;
}

/** Registry info for `id`, or a bounded label in base units when unknown. */
export function assetInfo(id: string, registry: Map<string, AssetInfo>): AssetInfo {
  return registry.get(id.toLowerCase()) ?? { symbol: shortHex(id, 4, 4).toUpperCase(), decimals: 0 };
}

/** Elapsed time, coarse enough to stay calm and exact enough to be useful. */
export function relativeTime(at: number, now = Date.now()): string {
  const delta = Math.max(0, now - at);
  if (delta < MINUTE) return "just now";
  if (delta < HOUR) return `${Math.floor(delta / MINUTE)} min ago`;
  if (delta < DAY) return `${Math.floor(delta / HOUR)} h ago`;
  if (delta < 7 * DAY) return `${Math.floor(delta / DAY)} d ago`;
  const date = new Date(at);
  const pad = (value: number): string => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

/** A counterparty is a @handle, an address blob or a note; never a wall of hex. */
export function counterpartyLabel(raw: string): string {
  const trimmed = raw.trim();
  if (trimmed.startsWith("@") || trimmed.length <= 22) return trimmed;
  return shortHex(trimmed, 10, 6);
}

/** Resolves one entry. Total: every entry the decoder accepted gets a line. */
export function activityLine(
  entry: HistoryEntry,
  registry: Map<string, AssetInfo>,
  now = Date.now(),
): ActivityLine {
  const info = assetInfo(entry.asset, registry);
  const { verb, sign } = VERBS[entry.kind];
  return {
    kind: entry.kind,
    verb,
    sign,
    amount: formatUnits(entry.amount, info.decimals),
    unit: info.symbol,
    counterparty: entry.counterparty ? counterpartyLabel(entry.counterparty) : null,
    when: relativeTime(entry.at, now),
    height: entry.height ?? null,
  };
}

/** The newest `count` entries as lines; history is already newest first. */
export function recentActivity(
  entries: HistoryEntry[],
  count: number,
  registry: Map<string, AssetInfo>,
  now = Date.now(),
): ActivityLine[] {
  return entries.slice(0, count).map((entry) => activityLine(entry, registry, now));
}
