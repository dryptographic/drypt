/**
 * The wallet unlocked for this session.
 *
 * The phrase derives keys inside the wasm wallet exactly once; screens share
 * that handle and the public address it implies. Locking (the header button,
 * idle timeout, or a hidden window) drops the keys, so nothing decrypted
 * outlives the vault's own lock. A reload starts locked.
 */

import { addressOf, type Address } from "./sealing.ts";
import { loadWasmWallet, loadWasmWatch, type WasmWallet, type WasmWatch } from "./wasm.ts";

/**
 * The session is either a full wallet - it can read and spend - or a watch:
 * a view key that can only read what arrives at one address. Surfaces narrow
 * on `mode` before touching a spend path.
 */
export type WalletSession =
  | { mode: "full"; wallet: WasmWallet; address: Address }
  | { mode: "watch"; wallet: WasmWatch; address: Address };

let current: WalletSession | null = null;
const listeners = new Set<(session: WalletSession | null) => void>();

function emit(): void {
  for (const listener of listeners) listener(current);
}

/**
 * Expands `phrase` and makes the wallet current. Null means the wasm bundle
 * is unavailable, so nothing could be derived.
 */
export async function unlockSession(phrase: string): Promise<WalletSession | null> {
  const wallet = await loadWasmWallet(phrase.trim());
  if (!wallet) return null;
  current?.wallet.lock?.();
  current = { mode: "full", wallet, address: addressOf(wallet.address()) };
  emit();
  return current;
}

/**
 * Follows `address` with a view key, making the watch current. Null means the
 * wasm bundle predates watches (rebuild it with `pnpm wasm`). Throws when the
 * key or address is malformed: that pair was checked against the bundle.
 */
export async function unlockWatchSession(
  viewKey: string,
  address: Address,
): Promise<WalletSession | null> {
  const wallet = await loadWasmWatch(viewKey.trim(), address);
  if (!wallet) return null;
  current?.wallet.lock?.();
  current = { mode: "watch", wallet, address: addressOf(wallet.address()) };
  emit();
  return current;
}

/** The unlocked wallet, or null. */
export function walletSession(): WalletSession | null {
  return current;
}

/** Drops the keys and notifies every screen. */
export function lockSession(): void {
  if (!current) return;
  current.wallet.lock?.();
  current = null;
  emit();
}

/** Runs `listener` on every unlock or lock; returns the unsubscribe. */
export function subscribeSession(
  listener: (session: WalletSession | null) => void,
): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

// The app's lock path announces itself before it reloads; a screen mounted in
// the same tick must already see an empty session.
if (typeof window !== "undefined") {
  window.addEventListener("drypt:lock", lockSession);
}
