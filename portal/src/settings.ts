/**
 * Portal preferences: how the app locks, what it shows, and where it dials.
 *
 * These are preferences, not custody: they live unencrypted in localStorage so
 * the shell can read them before the vault gate renders. The node token is
 * deliberately not one of them: the desktop shell keeps it in the OS keychain
 * and a browser keeps it for the session only (`main.ts`).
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
};

export const SETTINGS_KEY = "drypt.settings.v1";

export const DEFAULTS: PortalSettings = {
  idleMinutes: 5,
  lockOnHide: true,
  hideBalances: false,
  nodeEndpoint: "",
  transport: "http",
};

/** The idle choices offered by the settings screen, in minutes. */
export const IDLE_CHOICES = [1, 5, 15, 30, 60, 0] as const;

export type SettingsStorage = Pick<Storage, "getItem" | "setItem"> & Partial<Pick<Storage, "removeItem">>;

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
  };
}

/**
 * The saved preferences. An unreadable key means "defaults"; a present key
 * that is not JSON is corruption, surfaced once and cleared.
 */
export function loadSettings(storage: SettingsStorage = localStorage): PortalSettings {
  let raw: string | null;
  try {
    raw = storage.getItem(SETTINGS_KEY);
  } catch {
    return { ...DEFAULTS };
  }
  if (raw === null) return { ...DEFAULTS };
  try {
    JSON.parse(raw);
  } catch {
    console.warn(`${SETTINGS_KEY} held invalid JSON; cleared it`);
    storage.removeItem?.(SETTINGS_KEY);
    return { ...DEFAULTS };
  }
  return decode(raw);
}

/**
 * Removes a node token written by an older build and returns it.
 *
 * Tokens are no longer persisted with the preferences: the caller moves this
 * one to the keychain (desktop) or keeps it for the session (browser), so a
 * plaintext bearer token does not survive in localStorage.
 */
export function takeLegacyNodeToken(storage: SettingsStorage = localStorage): string {
  try {
    const raw = storage.getItem(SETTINGS_KEY);
    if (raw === null) return "";
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== "object" || parsed === null) return "";
    const value = parsed as Record<string, unknown>;
    if (typeof value.nodeToken !== "string" || value.nodeToken === "") return "";
    const token = value.nodeToken;
    delete value.nodeToken;
    storage.setItem(SETTINGS_KEY, JSON.stringify(value));
    return token;
  } catch {
    return "";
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
