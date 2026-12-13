/**
 * Portal preferences: how the app locks, what it shows, and where it dials.
 *
 * These are preferences, not custody: they live unencrypted in localStorage so
 * the shell can read them before the vault gate renders. The node token is the
 * one secret here, and the settings screen says so plainly - the desktop shell
 * keeps its own per-launch token in the keychain instead.
 */

export type Transport = "http" | "wasm";

export type PortalSettings = {
  /** Minutes of inactivity before locking; 0 means only an explicit lock. */
  idleMinutes: number;
  /** Lock when the tab or window is hidden. */
  lockOnHide: boolean;
  /** Mask amounts on Home and in the Wallet. */
  hideBalances: boolean;
  /** Node base URL; empty keeps the build default (or the Vite proxy). */
  nodeEndpoint: string;
  transport: Transport;
  /** Bearer token for a node started with DRYPT_SERVE_TOKEN. */
  nodeToken: string;
};

export const SETTINGS_KEY = "drypt.settings.v1";

export const DEFAULTS: PortalSettings = {
  idleMinutes: 5,
  lockOnHide: true,
  hideBalances: false,
  nodeEndpoint: "",
  transport: "http",
  nodeToken: "",
};

/** The idle choices offered by the settings screen, in minutes. */
export const IDLE_CHOICES = [1, 5, 15, 30, 60, 0] as const;

export type SettingsStorage = Pick<Storage, "getItem" | "setItem">;

const listeners = new Set<(settings: PortalSettings) => void>();

function decode(raw: string | null): PortalSettings {
  if (raw === null) return { ...DEFAULTS };
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return { ...DEFAULTS };
  }
  if (typeof parsed !== "object" || parsed === null) return { ...DEFAULTS };
  const value = parsed as Record<string, unknown>;
  const number = (candidate: unknown, fallback: number): number =>
    typeof candidate === "number" && Number.isFinite(candidate) && candidate >= 0
      ? Math.min(candidate, 24 * 60)
      : fallback;
  return {
    idleMinutes: number(value.idleMinutes, DEFAULTS.idleMinutes),
    lockOnHide: typeof value.lockOnHide === "boolean" ? value.lockOnHide : DEFAULTS.lockOnHide,
    hideBalances:
      typeof value.hideBalances === "boolean" ? value.hideBalances : DEFAULTS.hideBalances,
    nodeEndpoint: typeof value.nodeEndpoint === "string" ? value.nodeEndpoint : "",
    transport: value.transport === "wasm" ? "wasm" : "http",
    nodeToken: typeof value.nodeToken === "string" ? value.nodeToken : "",
  };
}

export function loadSettings(storage: SettingsStorage = localStorage): PortalSettings {
  try {
    return decode(storage.getItem(SETTINGS_KEY));
  } catch {
    return { ...DEFAULTS };
  }
}

/** Merges `patch` into the stored settings and returns the result. */
export function saveSettings(
  patch: Partial<PortalSettings>,
  storage: SettingsStorage = localStorage,
): PortalSettings {
  const next = { ...loadSettings(storage), ...patch };
  try {
    storage.setItem(SETTINGS_KEY, JSON.stringify(next));
  } catch {
    // A blocked storage keeps the defaults; the caller still gets `next` so
    // the running session honors what was just chosen.
  }
  for (const listener of listeners) listener(next);
  return next;
}

/** Runs `listener` on every save; returns the unsubscribe. */
export function subscribeSettings(
  listener: (settings: PortalSettings) => void,
): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}
