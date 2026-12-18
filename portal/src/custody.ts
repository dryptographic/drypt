/**
 * Encrypted custody: one sealed document for everything this browser holds.
 *
 * The plaintext stores: sealed notes, issuer seeds, minted notes, tracked
 * commitments, contacts and activity: migrate into `drypt.vault.v1` when the vault is
 * installed, and a legacy key is deleted only after the encrypted write that
 * carries it succeeded. The screens keep their synchronous read/write shape:
 * an installed vault is an in-memory document that persists in the background,
 * and a failed write surfaces as `drypt:custody-error` instead of vanishing.
 *
 * Slot values stay raw JSON strings, exactly as the legacy stores held them,
 * so each domain keeps its own strict decoder.
 */

export const VAULT_KEY = "drypt.vault.v1";

/**
 * The record schema this build writes. Schema 1 predates wallet identities:
 * it has no @handle, and there is no in-place upgrade, so the gate offers a
 * hard reset for it instead of unlocking into a half-identified session.
 */
export const VAULT_SCHEMA = 2;

export const SLOTS = [
  "notes",
  "issuers",
  "marks",
  "pool-positions",
  "minted",
  "tracked",
  "contacts",
  "history",
  "watch",
  "identity",
  "stakes",
] as const;

export type Slot = (typeof SLOTS)[number];

/** The plaintext stores this document replaces. */
export const LEGACY_KEYS: Record<Slot, string> = {
  notes: "drypt.notes.v1",
  issuers: "drypt.issuers",
  marks: "drypt.pending-marks",
  "pool-positions": "drypt.pool-positions",
  minted: "drypt.minted",
  tracked: "drypt.tracked",
  contacts: "drypt.addressbook.v1",
  history: "drypt.history.v1",
  watch: "drypt.watch.v1",
  // Identity is new with the vault schema that requires it; the plaintext key
  // exists only so a pre-custody build that wrote one still migrates.
  identity: "drypt.identity.v1",
  // Frozen stakes are new: the plaintext key only lets a pre-custody build's
  // list migrate. An older build drops this slot on its next write.
  stakes: "drypt.stakes.v1",
};

/** The decrypted document: one JSON string per custody slot. */
export type CustodyDocument = {
  version: 1;
  /** The active profile's slots. Every read and write goes through here. */
  slots: Partial<Record<Slot, string>>;
  /** The other profiles' slots, by name. */
  profiles?: Record<string, Partial<Record<Slot, string>>>;
  /** The active profile's name. */
  active?: string;
};

/** The profile every vault starts with. */
export const DEFAULT_PROFILE = "Main";

/** The slice of storage custody needs; tests pass a Map-backed double. */
export type CustodyStorage = Pick<Storage, "getItem" | "setItem" | "removeItem">;

export type CustodyCipher = {
  /** Encrypts the document text and returns the token stored beside it. */
  seal: (plaintext: string) => Promise<string>;
  /** Decrypts a token, or null when the key does not fit. */
  open: (token: string) => Promise<string | null>;
};

type Installed = {
  storage: CustodyStorage;
  cipher: CustodyCipher;
  document: CustodyDocument;
  /** Slots migrated from a legacy key whose deletion waits on the write. */
  pending: Slot[];
  writing: Promise<void>;
};

let installed: Installed | null = null;

export function emptyCustody(): CustodyDocument {
  return { version: 1, slots: {} };
}

/** The stored vault record: its ciphertext and the schema that wrote it. */
export type VaultRecord = { version: 1; schema: number; token: string };

/**
 * The stored vault record, if there is one. A record without a schema was
 * written by a build that predates wallet identities and reads as schema 1.
 */
export function readVaultRecord(storage: CustodyStorage = localStorage): VaultRecord | null {
  const raw = storage.getItem(VAULT_KEY);
  if (raw === null) return null;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== "object" || parsed === null) return null;
    const record = parsed as { version?: unknown; schema?: unknown; token?: unknown };
    if (record.version !== 1 || typeof record.token !== "string") return null;
    const schema =
      typeof record.schema === "number" && Number.isInteger(record.schema) && record.schema >= 1
        ? record.schema
        : 1;
    return { version: 1, schema, token: record.token };
  } catch {
    return null;
  }
}

/**
 * Decrypts the stored vault. Null means either "no vault yet" or "this key
 * does not fit"; callers that care check `readVaultRecord` first.
 */
export async function openCustody(
  storage: CustodyStorage,
  cipher: CustodyCipher,
): Promise<CustodyDocument | null> {
  const record = readVaultRecord(storage);
  if (!record) return null;
  const plaintext = await cipher.open(record.token);
  if (plaintext === null) return null;
  let parsed: unknown;
  try {
    parsed = JSON.parse(plaintext);
  } catch {
    return null;
  }
  if (typeof parsed !== "object" || parsed === null) return null;
  const document = parsed as { version?: unknown; slots?: unknown; profiles?: unknown; active?: unknown };
  if (document.version !== 1 || typeof document.slots !== "object" || document.slots === null) {
    return null;
  }
  const readSlots = (value: unknown): CustodyDocument["slots"] => {
    const slots: CustodyDocument["slots"] = {};
    if (typeof value !== "object" || value === null) return slots;
    const raw = value as Record<string, unknown>;
    for (const slot of SLOTS) {
      if (typeof raw[slot] === "string") slots[slot] = raw[slot];
    }
    return slots;
  };
  const opened: CustodyDocument = { version: 1, slots: readSlots(document.slots) };
  if (typeof document.profiles === "object" && document.profiles !== null) {
    const profiles: Record<string, CustodyDocument["slots"]> = {};
    for (const [name, value] of Object.entries(document.profiles as Record<string, unknown>)) {
      if (name.length === 0 || name.length > 32) continue;
      profiles[name] = readSlots(value);
    }
    if (Object.keys(profiles).length > 0) opened.profiles = profiles;
  }
  if (typeof document.active === "string" && document.active.length > 0 && document.active.length <= 32) {
    opened.active = document.active;
  }
  return opened;
}

/**
 * Makes `document` the live custody: every legacy store still present is
 * copied into it and persisted, and only a successful write deletes the
 * legacy keys.
 */
export function installCustody(
  storage: CustodyStorage,
  cipher: CustodyCipher,
  document: CustodyDocument,
): void {
  document.active ??= DEFAULT_PROFILE;
  installed = { storage, cipher, document, pending: [], writing: Promise.resolve() };
  for (const slot of SLOTS) {
    if (slot in document.slots) continue;
    const legacy = storage.getItem(LEGACY_KEYS[slot]);
    if (legacy === null) continue;
    document.slots[slot] = legacy;
    installed.pending.push(slot);
  }
  // Always write once: even an empty document must exist on disk, or the
  // next unlock would have no ciphertext to check the passphrase against.
  persist(installed);
}

/** Drops the in-memory document: after this, screens see the legacy stores. */
export function releaseCustody(): void {
  installed = null;
}

/** Whether an unlocked custody is installed. */
export function custodyInstalled(): boolean {
  return installed !== null;
}

/** The profile whose slots are live. */
export function activeProfile(): string {
  return installed?.document.active ?? DEFAULT_PROFILE;
}

/** Every profile name, the active one included, sorted. */
export function profileNames(): string[] {
  const document = installed?.document;
  if (!document) return [];
  const names = new Set(Object.keys(document.profiles ?? {}));
  names.add(document.active ?? DEFAULT_PROFILE);
  return [...names].sort((a, b) => a.localeCompare(b));
}

/**
 * One slot's raw JSON for any profile, active or not, or null. The active
 * profile reads through `document.slots`; every other one through `profiles`.
 */
export function profileSlot(name: string, slot: Slot): string | null {
  const document = installed?.document;
  if (!document) return null;
  const slots = name === (document.active ?? DEFAULT_PROFILE)
    ? document.slots
    : document.profiles?.[name];
  const value = slots?.[slot];
  return typeof value === "string" ? value : null;
}

/**
 * Makes `name` the live profile, stashing the current one first. The caller
 * should reload afterwards: screens hold values read from the old profile.
 */
export function switchProfile(name: string): boolean {
  if (!installed) return false;
  const document = installed.document;
  const current = document.active ?? DEFAULT_PROFILE;
  if (name === current) return true;
  const profiles = (document.profiles ??= {});
  profiles[current] = document.slots;
  document.slots = profiles[name] ?? {};
  document.active = name;
  persist(installed);
  return true;
}

/** Adds an empty profile and switches to it. */
export function createProfile(name: string): boolean {
  if (!installed) return false;
  const trimmed = name.trim();
  if (trimmed.length === 0 || trimmed.length > 32) return false;
  if (profileNames().includes(trimmed)) return false;
  const document = installed.document;
  const current = document.active ?? DEFAULT_PROFILE;
  const profiles = (document.profiles ??= {});
  profiles[current] = document.slots;
  profiles[trimmed] = {};
  document.slots = {};
  document.active = trimmed;
  persist(installed);
  return true;
}

/**
 * Opens a fresh account under a generated internal name and switches to it.
 *
 * The name keys the vault document; it is never shown. An account is labelled
 * by the @handle its identity gate claims, so asking for a name up front would
 * be a second, weaker identity. Returns the name, or null without a vault.
 */
export function createAccount(): string | null {
  const taken = new Set(profileNames());
  let n = taken.size + 1;
  while (taken.has(`Account ${n}`)) n++;
  const name = `Account ${n}`;
  return createProfile(name) ? name : null;
}

/** Deletes a non-active profile. The active one is refused. */
export function deleteProfile(name: string): boolean {
  if (!installed) return false;
  const document = installed.document;
  const current = document.active ?? DEFAULT_PROFILE;
  if (name === current) return false;
  if (!document.profiles || !(name in document.profiles)) return false;
  delete document.profiles[name];
  persist(installed);
  return true;
}

/** One slot's raw JSON, or null without a vault (or before migration). */
export function custodyValue(slot: Slot): string | null {
  const value = installed?.document.slots[slot];
  return typeof value === "string" ? value : null;
}

/**
 * Writes one slot. Returns false when no vault is installed, so the caller
 * falls back to the legacy store.
 */
export function setCustodyValue(slot: Slot, raw: string): boolean {
  if (!installed) return false;
  installed.document.slots[slot] = raw;
  persist(installed);
  return true;
}

/** Waits for every queued write to settle (tests and the lock path). */
export async function flushCustody(): Promise<void> {
  await installed?.writing;
}

function persist(active: Installed): void {
  active.writing = active.writing.then(() => flush(active));
}

async function flush(active: Installed): Promise<void> {
  // The document is mutable, so every queued write persists the latest state.
  const plaintext = JSON.stringify(active.document);
  try {
    const token = await active.cipher.seal(plaintext);
    active.storage.setItem(VAULT_KEY, JSON.stringify({ version: 1, schema: VAULT_SCHEMA, token }));
    for (const slot of active.pending.splice(0)) {
      active.storage.removeItem(LEGACY_KEYS[slot]);
    }
  } catch (error) {
    announce(`Could not save the encrypted vault: ${describe(error)}`);
  }
}

function describe(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function announce(message: string): void {
  if (typeof window !== "undefined") {
    window.dispatchEvent(new CustomEvent("drypt:custody-error", { detail: message }));
  }
}
