/**
 * Encrypted custody: one sealed document for everything this browser holds.
 *
 * The four plaintext stores - sealed notes, issuer seeds, minted notes, and
 * tracked commitments - migrate into `drypt.vault.v1` when the vault is
 * installed, and a legacy key is deleted only after the encrypted write that
 * carries it succeeded. The screens keep their synchronous read/write shape:
 * an installed vault is an in-memory document that persists in the background,
 * and a failed write surfaces as `drypt:custody-error` instead of vanishing.
 *
 * Slot values stay raw JSON strings, exactly as the legacy stores held them,
 * so each domain keeps its own strict decoder.
 */

export const VAULT_KEY = "drypt.vault.v1";

export const SLOTS = ["notes", "issuers", "minted", "tracked"] as const;

export type Slot = (typeof SLOTS)[number];

/** The plaintext stores this document replaces. */
export const LEGACY_KEYS: Record<Slot, string> = {
  notes: "drypt.notes.v1",
  issuers: "drypt.issuers",
  minted: "drypt.minted",
  tracked: "drypt.tracked",
};

/** The decrypted document: one JSON string per custody slot. */
export type CustodyDocument = {
  version: 1;
  slots: Partial<Record<Slot, string>>;
};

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

/** The stored vault record, if there is one. */
export function readVaultRecord(
  storage: CustodyStorage = localStorage,
): { version: 1; token: string } | null {
  const raw = storage.getItem(VAULT_KEY);
  if (raw === null) return null;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== "object" || parsed === null) return null;
    const record = parsed as { version?: unknown; token?: unknown };
    if (record.version !== 1 || typeof record.token !== "string") return null;
    return { version: 1, token: record.token };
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
  const document = parsed as { version?: unknown; slots?: unknown };
  if (document.version !== 1 || typeof document.slots !== "object" || document.slots === null) {
    return null;
  }
  const raw = document.slots as Record<string, unknown>;
  const slots: CustodyDocument["slots"] = {};
  for (const slot of SLOTS) {
    if (typeof raw[slot] === "string") slots[slot] = raw[slot];
  }
  return { version: 1, slots };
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
    active.storage.setItem(VAULT_KEY, JSON.stringify({ version: 1, token }));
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
