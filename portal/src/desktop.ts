/**
 * Bridge to the drypt desktop shell (Tauri 2).
 *
 * Tauri injects `window.__TAURI_INTERNALS__` into every page it hosts; its
 * `invoke` is exactly what the `@tauri-apps/api` package wraps. Reading that
 * primitive directly keeps the portal free of runtime JS dependencies and lets
 * the shell leave `withGlobalTauri` off, so the page gets no broader a surface
 * than the commands it actually calls. In a browser every call degrades to
 * `null`/`false` and the portal keeps using the Vite proxy or
 * `VITE_DRYPT_ENDPOINT`.
 */

type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

type TauriInternals = { invoke?: Invoke };

export type WindowPlacement = { x: number; y: number; width: number; height: number };

export type DesktopSettings = {
  node_endpoint: string;
  window: WindowPlacement | null;
};

type Outcome<T> = { ok: true; value: T } | { ok: false };

/** The shell's command invoker, or `null` in a browser. */
export function desktopInvoke(): Invoke | null {
  const internals = (window as Window & { __TAURI_INTERNALS__?: TauriInternals })
    .__TAURI_INTERNALS__;
  const invoke = internals?.invoke;
  return typeof invoke === "function" ? invoke : null;
}

/** Whether the portal is running inside the drypt desktop shell. */
export function isDesktop(): boolean {
  return desktopInvoke() !== null;
}

async function invokeCommand<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<Outcome<T>> {
  const invoke = desktopInvoke();
  if (!invoke) return { ok: false };
  try {
    return { ok: true, value: await invoke<T>(command, args) };
  } catch {
    return { ok: false };
  }
}

/** The shell's persisted settings, or `null` outside the desktop app. */
export async function desktopSettings(): Promise<DesktopSettings | null> {
  const outcome = await invokeCommand<DesktopSettings>("settings_get");
  return outcome.ok ? outcome.value : null;
}

/** Points the shell at another node; returns the stored settings on success. */
export async function setNodeEndpoint(endpoint: string): Promise<DesktopSettings | null> {
  const outcome = await invokeCommand<DesktopSettings>("settings_set_node_endpoint", {
    endpoint,
  });
  return outcome.ok ? outcome.value : null;
}

export type NodeStatus = {
  endpoint: string;
  running: boolean;
  starting: boolean;
  error: string | null;
};

/** The shell's node lifecycle, or `null` outside the desktop app. */
export async function nodeStatus(): Promise<NodeStatus | null> {
  const outcome = await invokeCommand<NodeStatus>("node_status");
  return outcome.ok ? outcome.value : null;
}

/**
 * The bearer token this launch gave the sidecar, or null when the node was
 * already running (or is remote).
 */
export async function nodeToken(): Promise<string | null> {
  const outcome = await invokeCommand<string | null>("node_token");
  return outcome.ok ? outcome.value : null;
}

/** The sidecar's recent output, newest last (desktop only). */
export async function nodeLog(lines = 40): Promise<string[]> {
  const outcome = await invokeCommand<string[]>("node_log", { lines });
  return outcome.ok ? outcome.value : [];
}

/** Re-attempts sidecar startup; returns whether the request was accepted. */
export async function nodeStart(): Promise<boolean> {
  return (await invokeCommand<null>("node_start")).ok;
}

/**
 * Takes down the sidecar this launch started; false when the app does not own
 * the node (or is not the desktop shell).
 */
export async function nodeStop(): Promise<boolean> {
  return (await invokeCommand<null>("node_stop")).ok;
}

export type VaultStatus = { initialized: boolean; unlocked: boolean };

/** The desktop vault's state, or `null` outside the desktop app. */
export async function vaultStatus(): Promise<VaultStatus | null> {
  const outcome = await invokeCommand<VaultStatus>("vault_status");
  return outcome.ok ? outcome.value : null;
}

/** Creates the master key on first run and unlocks it. */
export async function vaultInit(): Promise<VaultStatus | null> {
  const outcome = await invokeCommand<VaultStatus>("vault_init");
  return outcome.ok ? outcome.value : null;
}

/** Reads the keychain master key into this session. */
export async function vaultUnlock(): Promise<VaultStatus | null> {
  const outcome = await invokeCommand<VaultStatus>("vault_unlock");
  return outcome.ok ? outcome.value : null;
}

/** Drops the session key; the keychain copy stays. */
export async function vaultLock(): Promise<VaultStatus | null> {
  const outcome = await invokeCommand<VaultStatus>("vault_lock");
  return outcome.ok ? outcome.value : null;
}

/** Seals a document with the master key (desktop only); null on failure. */
export async function vaultSeal(plaintext: string): Promise<string | null> {
  const outcome = await invokeCommand<string>("vault_seal", { plaintext });
  return outcome.ok ? outcome.value : null;
}

/** Opens a document sealed by `vaultSeal`; null when the key does not fit. */
export async function vaultOpen(sealed: string): Promise<string | null> {
  const outcome = await invokeCommand<string>("vault_open", { sealed });
  return outcome.ok ? outcome.value : null;
}

/** A secret from the OS keychain, or `null` when absent (or on the web). */
export async function getSecret(name: string): Promise<string | null> {
  const outcome = await invokeCommand<string | null>("secret_get", { name });
  return outcome.ok ? outcome.value : null;
}

/** Stores a secret in the OS keychain. Returns whether it was written. */
export async function setSecret(name: string, secret: string): Promise<boolean> {
  return (await invokeCommand<null>("secret_set", { name, secret })).ok;
}

/**
 * Erases the vault master key. The page never names the key: the shell owns it
 * and this command is the only destructive path to it.
 */
export async function vaultForget(): Promise<VaultStatus | null> {
  const outcome = await invokeCommand<VaultStatus>("vault_forget");
  return outcome.ok ? outcome.value : null;
}

/**
 * Removes a secret from the OS keychain. Returns whether it is gone. The shell
 * refuses the reserved `vault.` namespace, so this can never touch the master
 * key.
 */
export async function deleteSecret(name: string): Promise<boolean> {
  return (await invokeCommand<null>("secret_delete", { name })).ok;
}
