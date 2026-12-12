/**
 * Note custody for the wallet: the sealed notes this browser holds.
 *
 * The ledger only ever sees a commitment, so the sealed note *is* the funds -
 * lose the ciphertext and the money is unrecoverable. Notes are small JSON
 * objects, so they live in browser custody (encrypted once the vault is
 * unlocked) until the user spends them.
 *
 * Nothing here can spend a note: opening one needs the wallet's keys, which
 * never leave `WasmWallet`. This module only parses, stores and lists
 * ciphertexts, and every field is checked strictly - a half-read note is a
 * lost note.
 */

import { custodyValue, setCustodyValue } from "./custody.ts";
import { count, exact, malformed, object, text } from "./json.ts";

/** A note as it travels between wallets: two KEM ciphertexts and a payload. */
export type SealedNote = {
  envelope: { view_ct: string; spend_ct: string; counter: number };
  payload: string;
};

/** A sealed note plus the commitment the ledger knows it by. */
export type StoredNote = { commitment: string; sealed: SealedNote };

/** The slice of localStorage custody needs; tests pass a Map-backed double. */
export type NoteStorage = Pick<Storage, "getItem" | "setItem">;

const STORE_KEY = "drypt.notes.v1";
const HEX = /^([0-9a-f]{2})+$/;
const COMMITMENT = /^[0-9a-f]{64}$/;

/** Canonical lower-case hex, so two spellings of one note stay one note. */
function hex(value: unknown, path: string): string {
  const raw = text(value, path).toLowerCase();
  if (!HEX.test(raw)) malformed(path, "an even-length hex string");
  return raw;
}

/** Strictly reads one sealed note from parsed JSON. */
export function readSealedNote(value: unknown): SealedNote {
  const note = object(value, "sealed note");
  exact(note, "sealed note", ["envelope", "payload"]);
  const envelope = object(note.envelope, "sealed note.envelope");
  exact(envelope, "sealed note.envelope", ["view_ct", "spend_ct", "counter"]);
  return {
    envelope: {
      view_ct: hex(envelope.view_ct, "sealed note.envelope.view_ct"),
      spend_ct: hex(envelope.spend_ct, "sealed note.envelope.spend_ct"),
      counter: count(envelope.counter, "sealed note.envelope.counter"),
    },
    payload: hex(note.payload, "sealed note.payload"),
  };
}

/** Parses the JSON a sender hands over: `{"envelope":{...},"payload":hex}`. */
export function parseSealedNote(raw: string): SealedNote {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    throw new Error("The sealed note is not JSON.");
  }
  return readSealedNote(parsed);
}

/**
 * Reads the stored notes, dropping entries that no longer decode.
 *
 * Storage is written whole by this module, so an undecodable entry means
 * tampering or a partial write from another version - it is skipped rather
 * than blocking the wallet, and never silently rewritten until the user acts.
 */
export function loadNotes(storage: NoteStorage = localStorage): StoredNote[] {
  let parsed: unknown;
  try {
    parsed = JSON.parse(custodyValue("notes") ?? storage.getItem(STORE_KEY) ?? "[]");
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) return [];
  const notes: StoredNote[] = [];
  for (const entry of parsed) {
    try {
      const stored = object(entry, "stored note");
      exact(stored, "stored note", ["commitment", "sealed"]);
      const commitment = text(stored.commitment, "stored note.commitment").toLowerCase();
      if (!COMMITMENT.test(commitment)) continue;
      notes.push({ commitment, sealed: readSealedNote(stored.sealed) });
    } catch {
      continue;
    }
  }
  return notes;
}

/** Persists the whole list. Throws (e.g. quota) so the screen can say so. */
export function saveNotes(notes: StoredNote[], storage: NoteStorage = localStorage): void {
  const raw = JSON.stringify(notes);
  if (!setCustodyValue("notes", raw)) storage.setItem(STORE_KEY, raw);
}

/**
 * Adds a note, replacing any entry with the same commitment: a commitment is
 * derived from the note, so two entries for it can only be the same note.
 */
export function addNote(notes: StoredNote[], note: StoredNote): StoredNote[] {
  return [...notes.filter((entry) => entry.commitment !== note.commitment), note];
}

export function removeNote(notes: StoredNote[], commitment: string): StoredNote[] {
  return notes.filter((entry) => entry.commitment !== commitment);
}
