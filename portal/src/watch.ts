/**
 * The watch-only account: a view key over one address, kept in custody.
 *
 * A watch can recognise and read incoming notes and can never spend them.
 * The pair is stored in the same encrypted document as notes (under the
 * `watch` slot) and decoded strictly on the way back in, so a tampered key
 * never reaches the wasm watch.
 */

import { custodyValue, setCustodyValue } from "./custody.ts";
import { exact, malformed, object, text } from "./json.ts";

export type WatchAccount = {
  /** 64 bytes of view key, hex. */
  view_key: string;
  address: { view_pk: string; spend_pk: string };
};

/** The slice of localStorage a watch needs; tests pass a double. */
export type WatchStorage = Pick<Storage, "getItem" | "setItem"> & Partial<Pick<Storage, "removeItem">>;

export const STORE_KEY = "drypt.watch.v1";

const HEX = /^([0-9a-f]{2})+$/;

/** Canonical lower-case hex, so two spellings of one key stay one key. */
function key(value: unknown, path: string): string {
  const raw = text(value, path).toLowerCase();
  if (!HEX.test(raw)) malformed(path, "an even-length hex string");
  return raw;
}

/** Reads one watch account from parsed JSON, rejecting anything off-shape. */
export function decodeWatchAccount(value: unknown): WatchAccount {
  const account = object(value, "watch account");
  exact(account, "watch account", ["address", "view_key"]);
  const view_key = key(account.view_key, "watch.view_key");
  if (view_key.length !== 128) malformed("watch.view_key", "a 64-byte hex view key");
  const address = object(account.address, "watch.address");
  exact(address, "watch.address", ["spend_pk", "view_pk"]);
  return {
    view_key,
    address: {
      view_pk: key(address.view_pk, "watch.address.view_pk"),
      spend_pk: key(address.spend_pk, "watch.address.spend_pk"),
    },
  };
}

/**
 * The saved watch account, or null when there is none or it no longer decodes.
 * An unreadable slot means "none"; corrupt JSON is surfaced once and cleared.
 */
export function loadWatchAccount(storage: WatchStorage = localStorage): WatchAccount | null {
  let raw: string | null;
  try {
    raw = custodyValue("watch") ?? storage.getItem(STORE_KEY);
  } catch {
    return null;
  }
  if (raw === null) return null;
  try {
    return decodeWatchAccount(JSON.parse(raw));
  } catch {
    console.warn(`${STORE_KEY} held an undecodable watch account; cleared it`);
    storage.removeItem?.(STORE_KEY);
    return null;
  }
}

/** Persists the account, re-checking it so a bad pair is never written. */
export function saveWatchAccount(
  account: WatchAccount,
  storage: WatchStorage = localStorage,
): void {
  const raw = JSON.stringify(decodeWatchAccount(account));
  if (!setCustodyValue("watch", raw)) storage.setItem(STORE_KEY, raw);
}

/**
 * Forgets the saved account, so the next load does not reopen a watch the
 * user abandoned. An empty value decodes as "no account" on read.
 */
export function clearWatchAccount(storage: WatchStorage = localStorage): void {
  if (!setCustodyValue("watch", "")) storage.setItem(STORE_KEY, "");
}
