/**
 * Web vault key handling: the passphrase-derived token format, its Argon2id
 * derivation and ChaCha20-Poly1305 sealing, plus the maintenance operations
 * on top of it: restoring a recovery kit and changing the passphrase.
 *
 * The unlock gate (`vault-gate.ts`) and the Settings screen both use this
 * module so the token format is written in exactly one place.
 */

import {
  flushCustody,
  installCustody,
  openCustody,
  readVaultRecord,
  VAULT_KEY,
  type CustodyCipher,
  type CustodyStorage,
  type VaultRecord,
} from "./custody.ts";

export type RecoveryKit = {
  version: 1;
  kind: "drypt-recovery";
  exportedAt: string;
  vault: VaultRecord;
};
import { loadVaultGlue } from "./wasm.ts";

/** OWASP's Argon2id baseline: 19 MiB, two passes, one lane. */
export const KDF = { m: 19_456, t: 2, p: 1 } as const;

/** The stretching parameters, carried in the token because a kit may travel. */
export type Kdf = { salt: string; m: number; t: number; p: number };

/** The token stored inside `drypt.vault.v1`: the KDF parameters and one ciphertext. */
export type WebToken = { kdf: Kdf; nonce: string; sealed: string };

/**
 * The passphrase-derived primitives. The app uses the wasm bundle; tests
 * inject a deterministic stand-in so the flow runs without one.
 */
export type VaultPrimitives = {
  deriveKey: (passphrase: string, kdf: Kdf) => Promise<string>;
  seal: (key: string, nonce: string, plaintext: string) => Promise<string>;
  open: (key: string, nonce: string, sealed: string) => Promise<string | null>;
};

export function randomHex(bytes: number): string {
  const buffer = new Uint8Array(bytes);
  crypto.getRandomValues(buffer);
  return Array.from(buffer, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

/** Parses and validates a stored token. Null means unreadable or weakened. */
export function webToken(token: string): WebToken | null {
  try {
    const parsed: unknown = JSON.parse(token);
    if (typeof parsed !== "object" || parsed === null) return null;
    const value = parsed as Record<string, unknown>;
    const kdf = value.kdf as Record<string, unknown> | undefined;
    if (
      typeof value.nonce !== "string" ||
      typeof value.sealed !== "string" ||
      typeof kdf !== "object" ||
      kdf === null ||
      typeof kdf.salt !== "string" ||
      typeof kdf.m !== "number" ||
      typeof kdf.t !== "number" ||
      typeof kdf.p !== "number"
    ) {
      return null;
    }
    // The parameters travel with the token, so they are attacker-editable: a
    // restored kit must not be able to weaken the passphrase's stretching.
    if (kdf.m < 8_192 || kdf.m > 1_048_576 || kdf.t < 1 || kdf.t > 10 || kdf.p < 1 || kdf.p > 4) {
      return null;
    }
    return {
      kdf: { salt: kdf.salt, m: kdf.m, t: kdf.t, p: kdf.p },
      nonce: value.nonce,
      sealed: value.sealed,
    };
  } catch {
    return null;
  }
}

function answer(raw: string): { value?: string; error?: string } {
  try {
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== "object" || parsed === null) return { error: "The vault bundle answered nothing." };
    const value = parsed as Record<string, unknown>;
    if (typeof value.error === "string") return { error: value.error };
    for (const field of ["key", "sealed", "opened"]) {
      if (typeof value[field] === "string") return { value: value[field] };
    }
    return { error: "The vault bundle answered in an unknown shape." };
  } catch {
    return { error: "The vault bundle answered malformed JSON." };
  }
}

/** The wasm-backed primitives: Argon2id key derivation and ChaCha20 sealing. */
export function wasmPrimitives(): VaultPrimitives {
  return {
    async deriveKey(passphrase, kdf) {
      const glue = await loadVaultGlue();
      if (!glue) throw new Error("The in-page vault bundle is missing. Rebuild it with `pnpm wasm`.");
      const result = answer(glue.vault_key(passphrase, kdf.salt, kdf.m, kdf.t, kdf.p));
      if (result.value === undefined) throw new Error(result.error ?? "Key derivation failed.");
      return result.value;
    },
    async seal(key, nonce, plaintext) {
      const glue = await loadVaultGlue();
      if (!glue) throw new Error("The in-page vault bundle is missing. Rebuild it with `pnpm wasm`.");
      const result = answer(glue.vault_seal(key, nonce, plaintext));
      if (result.value === undefined) throw new Error(result.error ?? "Sealing failed.");
      return result.value;
    },
    async open(key, nonce, sealed) {
      const glue = await loadVaultGlue();
      if (!glue) return null;
      const result = answer(glue.vault_open(key, nonce, sealed));
      return result.value ?? null;
    },
  };
}

/** A custody cipher for one derived key, producing the stored token shape. */
export async function webCipher(
  key: string,
  kdf: Kdf,
  primitives: VaultPrimitives = wasmPrimitives(),
): Promise<CustodyCipher> {
  return {
    async seal(plaintext) {
      const nonce = randomHex(12);
      const sealed = await primitives.seal(key, nonce, plaintext);
      return JSON.stringify({ kdf, nonce, sealed });
    },
    async open(token) {
      const parsed = webToken(token);
      if (!parsed) return null;
      return await primitives.open(key, parsed.nonce, parsed.sealed);
    },
  };
}

/**
 * Reads a recovery kit file and returns the vault record it carries. The kit
 * is the encrypted vault itself, so it travels without any key material.
 */
export function readRecoveryKit(text: string): VaultRecord {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    throw new Error("That is not a drypt recovery kit.");
  }
  if (typeof parsed !== "object" || parsed === null) {
    throw new Error("That is not a drypt recovery kit.");
  }
  const kit = parsed as { kind?: unknown; vault?: unknown };
  if (kit.kind !== "drypt-recovery") throw new Error("That is not a drypt recovery kit.");
  const vault = kit.vault as { version?: unknown; schema?: unknown; token?: unknown } | undefined;
  if (!vault || vault.version !== 1 || typeof vault.token !== "string") {
    throw new Error("The kit has no readable vault record.");
  }
  // The kit carries the schema it was exported from: a kit from a pre-identity
  // vault restores as one, and the gate's hard reset still guards it.
  const schema = typeof vault.schema === "number" ? vault.schema : 1;
  return { version: 1, schema, token: vault.token };
}

/** The recovery kit for a stored record: the encrypted vault, nothing more. */
export function recoveryKit(record: VaultRecord): RecoveryKit {
  return {
    version: 1,
    kind: "drypt-recovery",
    exportedAt: new Date().toISOString(),
    vault: record,
  };
}

/**
 * Writes a recovery kit's vault record into `storage`, replacing whatever is
 * there. The caller reloads so the unlock gate re-reads it.
 */
export function restoreRecoveryKit(storage: CustodyStorage, text: string): VaultRecord {
  const record = readRecoveryKit(text);
  storage.setItem(VAULT_KEY, JSON.stringify(record));
  return record;
}

/**
 * Re-seals the unlocked web vault under `nextPassphrase`.
 *
 * The current passphrase must open the stored record, and the new one is
 * stretched with a fresh salt. The re-installed custody document writes the
 * new record itself, so a failure leaves the old token in place.
 */
export async function changePassphrase(
  storage: CustodyStorage,
  currentPassphrase: string,
  nextPassphrase: string,
  primitives: VaultPrimitives = wasmPrimitives(),
): Promise<void> {
  if (nextPassphrase.length < 12) throw new Error("Use at least 12 characters.");
  // Any queued write still holds the old key: let it land before reading.
  await flushCustody();
  const record = readVaultRecord(storage);
  if (!record) throw new Error("No vault is stored in this browser.");
  const token = webToken(record.token);
  if (!token) throw new Error("The stored vault is not readable by this version.");
  const currentKey = await primitives.deriveKey(currentPassphrase, token.kdf);
  const currentCipher = await webCipher(currentKey, token.kdf, primitives);
  const document = await openCustody(storage, currentCipher);
  if (document === null) throw new Error("That passphrase does not open the vault.");
  const kdf: Kdf = { salt: randomHex(16), ...KDF };
  const nextKey = await primitives.deriveKey(nextPassphrase, kdf);
  const nextCipher = await webCipher(nextKey, kdf, primitives);
  installCustody(storage, nextCipher, document);
  await flushCustody();
}
