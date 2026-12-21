/**
 * Activity history: what this browser did with money, newest first.
 *
 * A receipt that scrolls away is not a record. Every send and import appends
 * one entry here (in custody beside the notes), so a user can answer "what did
 * I do with that note?" after the toast is gone. Entries are display metadata
 * only, the sealed notes remain the funds, and the list is capped so it can
 * never grow without bound.
 */

import { custodyValue, setCustodyValue } from "./custody.ts";
import { count, exact, malformed, object, text } from "./json.ts";

/** What happened: money left, money arrived, or a coin was minted. */
export type HistoryKind = "send" | "receive" | "mint";

/** One line of activity. Amounts are base units as decimal strings. */
export type HistoryEntry = {
  kind: HistoryKind;
  /** Milliseconds since the epoch, for ordering and display. */
  at: number;
  /** Asset id the amount is denominated in. */
  asset: string;
  amount: string;
  /** Where it went or came from: an address JSON, a @handle, or a note. */
  counterparty?: string;
  /** The note commitment this entry is about, when there is one. */
  commitment?: string;
  /** The block that settled it, once submitted. */
  block?: string;
  height?: number;
};

/** The slice of localStorage history needs; tests pass a double. */
export type HistoryStorage = Pick<Storage, "getItem" | "setItem">;

export const STORE_KEY = "drypt.history.v1";

/** Old entries age out rather than filling custody forever. */
export const MAX_ENTRIES = 100;

const KINDS: readonly HistoryKind[] = ["send", "receive", "mint"];
const HEX = /^([0-9a-f]{2})+$/;
const DECIMAL = /^(0|[1-9][0-9]*)$/;

function optionalHex(value: unknown, path: string): string | undefined {
  if (value === undefined) return undefined;
  const raw = text(value, path).toLowerCase();
  if (!HEX.test(raw)) malformed(path, "an even-length hex string");
  return raw;
}

/** Strictly reads one entry from parsed JSON. */
export function readEntry(value: unknown): HistoryEntry {
  const entry = object(value, "history entry");
  const fields = ["kind", "at", "asset", "amount"];
  for (const optional of ["counterparty", "commitment", "block", "height"]) {
    if (entry[optional] !== undefined) fields.push(optional);
  }
  exact(entry, "history entry", fields);
  const kind = text(entry.kind, "history entry.kind") as HistoryKind;
  if (!KINDS.includes(kind)) malformed("history entry.kind", "send, receive or mint");
  const at = count(entry.at, "history entry.at");
  const asset = text(entry.asset, "history entry.asset").toLowerCase();
  if (!HEX.test(asset)) malformed("history entry.asset", "an even-length hex asset id");
  const amount = text(entry.amount, "history entry.amount");
  if (!DECIMAL.test(amount)) malformed("history entry.amount", "a whole number of base units");
  const result: HistoryEntry = { kind, at, asset, amount };
  const counterparty = entry.counterparty;
  if (counterparty !== undefined) result.counterparty = text(counterparty, "history entry.counterparty");
  const commitment = optionalHex(entry.commitment, "history entry.commitment");
  if (commitment !== undefined) result.commitment = commitment;
  const block = optionalHex(entry.block, "history entry.block");
  if (block !== undefined) result.block = block;
  if (entry.height !== undefined) {
    if (typeof entry.height !== "number" || !Number.isSafeInteger(entry.height) || entry.height < 0) {
      malformed("history entry.height", "a non-negative integer");
    }
    result.height = entry.height;
  }
  return result;
}

/** Reads the saved activity, newest first, dropping entries that no longer decode. */
export function loadHistory(storage: HistoryStorage = localStorage): HistoryEntry[] {
  let parsed: unknown;
  try {
    parsed = JSON.parse(custodyValue("history") ?? storage.getItem(STORE_KEY) ?? "[]");
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) return [];
  const entries: HistoryEntry[] = [];
  for (const entry of parsed) {
    try {
      entries.push(readEntry(entry));
    } catch {
      continue;
    }
    if (entries.length >= MAX_ENTRIES) break;
  }
  return entries;
}

/** Persists the whole list. Throws (e.g. quota) so the screen can say so. */
export function saveHistory(entries: HistoryEntry[], storage: HistoryStorage = localStorage): void {
  const raw = JSON.stringify(entries.slice(0, MAX_ENTRIES));
  if (!setCustodyValue("history", raw)) storage.setItem(STORE_KEY, raw);
}

/** Puts `entry` at the front, capped; identical consecutive sends still record. */
export function record(entries: HistoryEntry[], entry: HistoryEntry): HistoryEntry[] {
  return [entry, ...entries].slice(0, MAX_ENTRIES);
}

/**
 * Appends one entry to the stored history: a screen that is not the Wallet
 * (the Create wizard) keeps the ledger complete without holding the list.
 */
export function appendHistory(entry: HistoryEntry, storage: HistoryStorage = localStorage): void {
  saveHistory(record(loadHistory(storage), entry), storage);
}

/** Drops everything; the caller persists the empty list. */
export function clearHistory(): HistoryEntry[] {
  return [];
}
