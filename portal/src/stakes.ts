/**
 * The stakes this vault has frozen, so a staked note cannot be spent twice.
 *
 * Stake custody belongs to the staking program, not to this browser: this is
 * the local mirror the wallet reads to mark a note frozen and keep it out of
 * the send picker. A note leaves the list when its stake is thawed.
 */

import { custodyValue, setCustodyValue } from "./custody.ts";
import { exact, object, text, wad } from "./json.ts";

export type FrozenStake = {
  /** The stake's public id, as the reward account knows it. */
  id: string;
  /** The frozen note's commitment: the wallet marks it unspendable. */
  commitment: string;
  asset: string;
  /** Base units. */
  amount: string;
  stake_height: string;
  unlock_height: string;
};

/** The slice of localStorage custody needs; tests pass a Map-backed double. */
export type StakeStorage = Pick<Storage, "getItem" | "setItem">;

const STORE_KEY = "drypt.stakes.v1";
const FIELDS = [
  "id",
  "commitment",
  "asset",
  "amount",
  "stake_height",
  "unlock_height",
] as const;

/**
 * Reads the frozen stakes, dropping entries that no longer decode: a partial
 * write must not block the wallet, and a note is never silently unfrozen.
 */
export function loadStakes(storage: StakeStorage = localStorage): FrozenStake[] {
  let parsed: unknown;
  try {
    parsed = JSON.parse(custodyValue("stakes") ?? storage.getItem(STORE_KEY) ?? "[]");
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) return [];
  const stakes: FrozenStake[] = [];
  for (const entry of parsed) {
    try {
      const stake = object(entry, "frozen stake");
      exact(stake, "frozen stake", FIELDS);
      stakes.push({
        id: text(stake.id, "frozen stake.id").toLowerCase(),
        commitment: text(stake.commitment, "frozen stake.commitment").toLowerCase(),
        asset: text(stake.asset, "frozen stake.asset").toLowerCase(),
        amount: wad(stake.amount, "frozen stake.amount"),
        stake_height: wad(stake.stake_height, "frozen stake.stake_height"),
        unlock_height: wad(stake.unlock_height, "frozen stake.unlock_height"),
      });
    } catch {
      continue;
    }
  }
  return stakes;
}

/** Persists the whole list. Throws (e.g. quota) so the screen can say so. */
export function saveStakes(stakes: FrozenStake[], storage: StakeStorage = localStorage): void {
  const raw = JSON.stringify(stakes);
  if (!setCustodyValue("stakes", raw)) storage.setItem(STORE_KEY, raw);
}

/** Adds a stake, replacing any entry with the same id or the same note. */
export function addStake(stakes: FrozenStake[], stake: FrozenStake): FrozenStake[] {
  return [
    ...stakes.filter(
      (entry) => entry.id !== stake.id && entry.commitment !== stake.commitment,
    ),
    stake,
  ];
}

export function removeStake(stakes: FrozenStake[], id: string): FrozenStake[] {
  return stakes.filter((entry) => entry.id !== id);
}

/** The commitments the send picker must refuse, frozen for good. */
export function frozenCommitments(stakes: FrozenStake[]): Set<string> {
  return new Set(stakes.map((stake) => stake.commitment));
}
