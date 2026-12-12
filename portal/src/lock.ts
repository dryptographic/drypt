/**
 * Auto-lock: five minutes idle, the window hidden (desktop), or the header
 * button. Locking drops custody and the wallet, tells the shell to drop its
 * session key, and reloads into the gate - no decrypted state survives.
 */

import { releaseCustody } from "./custody.ts";
import { vaultLock } from "./desktop.ts";

/** How long the app may sit untouched before it locks. */
export const IDLE_MS = 5 * 60_000;

type TimerHandle = unknown;

export type Timers = {
  set: (callback: () => void, ms: number) => TimerHandle;
  clear: (handle: TimerHandle) => void;
};

const runtimeTimers: Timers = {
  set: (callback, ms) => window.setTimeout(callback, ms),
  clear: (handle) => window.clearTimeout(handle as number),
};

export type IdleLock = { touch: () => void; stop: () => void };

/**
 * The idle state machine: every activity re-arms one timer, and only the
 * latest one may fire.
 */
export function createIdleLock(
  idleMs: number,
  onIdle: () => void,
  timers: Timers = runtimeTimers,
): IdleLock {
  let handle: TimerHandle | null = null;
  let stopped = false;

  function arm(): void {
    if (stopped) return;
    if (handle !== null) timers.clear(handle);
    handle = timers.set(() => {
      handle = null;
      if (!stopped) onIdle();
    }, idleMs);
  }

  arm();
  return {
    touch: arm,
    stop: () => {
      stopped = true;
      if (handle !== null) timers.clear(handle);
      handle = null;
    },
  };
}

/** Locks now: custody and the wallet go, the shell key goes, then reload. */
export function lockNow(): void {
  releaseCustody();
  window.dispatchEvent(new Event("drypt:lock"));
  void Promise.resolve(vaultLock()).finally(() => window.location.reload());
}
