/**
 * The opened notes every screen shares.
 *
 * The Wallet opens each stored note once and publishes what it read; the
 * Market's stake picker subscribes to that list instead of opening notes a
 * second time. A holding is only what the commitment proves is ours, so a
 * note addressed to someone else never enters the list.
 */

import { loadNotes } from "./notes.ts";
import { fetchNote } from "./rpc.ts";
import { openedNote } from "./sealing.ts";
import { walletSession } from "./session.ts";

export type Holding = {
  commitment: string;
  asset: string;
  /** Base units, as the wasm wallet's decimal string. */
  amount: string;
  nullifier: string;
  /** On the node's ledger: an off-chain note cannot be spent or staked. */
  onChain: boolean;
};

type Listener = (holdings: readonly Holding[]) => void;

const HEX64 = /^[0-9a-f]{64}$/;
const UNITS = /^(0|[1-9][0-9]*)$/;

let current: readonly Holding[] = [];
const listeners = new Set<Listener>();

/** A holding is only publishable when its identity is well formed. */
function valid(entry: Holding): boolean {
  return (
    HEX64.test(entry.commitment) &&
    entry.asset.length > 0 &&
    UNITS.test(entry.amount) &&
    HEX64.test(entry.nullifier)
  );
}

function same(a: readonly Holding[], b: readonly Holding[]): boolean {
  if (a.length !== b.length) return false;
  return a.every((entry, index) => {
    const other = b[index];
    return (
      entry.commitment === other.commitment &&
      entry.asset === other.asset &&
      entry.amount === other.amount &&
      entry.nullifier === other.nullifier &&
      entry.onChain === other.onChain
    );
  });
}

/**
 * Replaces the shared list with `entries`. Invalid rows are dropped rather
 * than trusted, duplicates keep the first, and listeners fire only on a real
 * change.
 */
export function publishHoldings(entries: readonly Holding[]): void {
  const seen = new Set<string>();
  const next: Holding[] = [];
  for (const entry of entries) {
    if (!valid(entry) || seen.has(entry.commitment)) continue;
    seen.add(entry.commitment);
    next.push({ ...entry });
  }
  if (same(current, next)) return;
  current = next;
  for (const listener of listeners) listener(current);
}

/** Forgets notes that left custody: sent, removed, or locked away. */
export function forgetHoldings(commitments: readonly string[]): void {
  const gone = new Set(commitments);
  publishHoldings(current.filter((entry) => !gone.has(entry.commitment)));
}

/** Drops everything: a lock must not leave decrypted note facts behind. */
export function clearHoldings(): void {
  publishHoldings([]);
}

export function loadHoldings(): readonly Holding[] {
  return current;
}

export function subscribeHoldings(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/**
 * The holdings grouped by asset, each asset's notes richest first: the stake
 * picker lists a coin's notes in the order a user would choose them.
 */
export function holdingsByAsset(holdings: readonly Holding[] = current): Map<string, Holding[]> {
  const grouped = new Map<string, Holding[]>();
  for (const entry of holdings) {
    const list = grouped.get(entry.asset) ?? [];
    list.push(entry);
    grouped.set(entry.asset, list);
  }
  for (const list of grouped.values()) {
    list.sort((a, b) => {
      const left = BigInt(a.amount);
      const right = BigInt(b.amount);
      if (left === right) return a.commitment.localeCompare(b.commitment);
      return left > right ? -1 : 1;
    });
  }
  return grouped;
}

/**
 * Opens the stored notes when nothing has published yet: Market can be the
 * first screen after an unlock, and it still needs the note identities the
 * Wallet would have read. A note that fails to open (foreign, corrupt, or
 * from an older bundle) is simply not a holding.
 */
export async function ensureHoldings(): Promise<void> {
  if (current.length > 0) return;
  const session = walletSession();
  if (!session || session.mode !== "full") return;
  const entries: Holding[] = [];
  for (const note of loadNotes()) {
    let read;
    try {
      read = openedNote(session.wallet.open_note(JSON.stringify(note.sealed)));
    } catch {
      // A note that does not open is not ours to list.
      continue;
    }
    if (read.commitment !== note.commitment) continue;
    // A node outage is not proof the note is gone: list it as off-chain
    // instead of silently dropping it from the holdings.
    let onChain = false;
    try {
      onChain = (await fetchNote(note.commitment)) !== null;
    } catch {
      onChain = false;
    }
    entries.push({
      commitment: read.commitment,
      asset: read.asset,
      amount: read.amount,
      nullifier: read.nullifier,
      onChain,
    });
  }
  publishHoldings(entries);
}
