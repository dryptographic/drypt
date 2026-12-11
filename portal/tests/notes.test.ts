/**
 * Note custody: strict sealed-note decoding and the browser-side store.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  addNote,
  loadNotes,
  parseSealedNote,
  readSealedNote,
  removeNote,
  saveNotes,
  type NoteStorage,
  type SealedNote,
  type StoredNote,
} from "../src/notes.ts";

class MemoryStorage implements NoteStorage {
  private data = new Map<string, string>();

  getItem(key: string): string | null {
    return this.data.get(key) ?? null;
  }

  setItem(key: string, value: string): void {
    this.data.set(key, value);
  }
}

const SEALED: SealedNote = {
  envelope: { view_ct: "0a0b", spend_ct: "0c0d", counter: 7 },
  payload: "deadbeef",
};

const COMMITMENT = "ab".repeat(32);

function stored(sealed: SealedNote = SEALED, commitment = COMMITMENT): StoredNote {
  return { commitment, sealed };
}

const JSON_SEALED = JSON.stringify(SEALED);

test("parseSealedNote reads the sender's JSON and canonicalizes hex", () => {
  assert.deepEqual(parseSealedNote(JSON_SEALED), SEALED);

  const upper = JSON.stringify({
    envelope: { view_ct: "0A0B", spend_ct: "0C0D", counter: 7 },
    payload: "DEADBEEF",
  });
  assert.deepEqual(parseSealedNote(upper), SEALED);
});

test("parseSealedNote rejects anything off-contract", () => {
  const bad = [
    "",
    "not json",
    "null",
    "[]",
    JSON.stringify({ envelope: SEALED.envelope }),
    JSON.stringify({ ...SEALED, extra: 1 }),
    JSON.stringify({ envelope: { ...SEALED.envelope, counter: -1 }, payload: SEALED.payload }),
    JSON.stringify({ envelope: { ...SEALED.envelope, counter: 1.5 }, payload: SEALED.payload }),
    JSON.stringify({ envelope: { ...SEALED.envelope, counter: "7" }, payload: SEALED.payload }),
    JSON.stringify({ envelope: { ...SEALED.envelope, view_ct: "abc" }, payload: SEALED.payload }),
    JSON.stringify({ envelope: { ...SEALED.envelope, spend_ct: "zz" }, payload: SEALED.payload }),
    JSON.stringify({ envelope: SEALED.envelope, payload: "" }),
    JSON.stringify({ envelope: SEALED.envelope, payload: 7 }),
  ];
  for (const raw of bad) {
    assert.throws(() => parseSealedNote(raw), undefined, raw);
  }
});

test("readSealedNote checks the parsed value, not the JSON", () => {
  assert.deepEqual(readSealedNote(SEALED), SEALED);
  assert.throws(() => readSealedNote("nope"));
  assert.throws(() => readSealedNote({ envelope: SEALED.envelope }));
});

test("notes round-trip through storage", () => {
  const storage = new MemoryStorage();
  assert.deepEqual(loadNotes(storage), []);

  const notes = [stored(), stored({ ...SEALED, payload: "0102" }, "cd".repeat(32))];
  saveNotes(notes, storage);
  assert.deepEqual(loadNotes(storage), notes);
});

test("loadNotes tolerates corrupt storage and skips bad entries", () => {
  const storage = new MemoryStorage();
  storage.setItem("drypt.notes.v1", "{");
  assert.deepEqual(loadNotes(storage), []);

  storage.setItem("drypt.notes.v1", "{}");
  assert.deepEqual(loadNotes(storage), []);

  const good = stored();
  storage.setItem(
    "drypt.notes.v1",
    JSON.stringify([
      good,
      { commitment: "not hex", sealed: SEALED },
      { commitment: COMMITMENT },
      { commitment: COMMITMENT, sealed: { envelope: SEALED.envelope, payload: "0" } },
      "junk",
    ]),
  );
  assert.deepEqual(loadNotes(storage), [good]);
});

test("addNote replaces by commitment and keeps the rest", () => {
  const first = stored();
  const other = stored({ ...SEALED, payload: "0102" }, "cd".repeat(32));
  const replaced = stored({ ...SEALED, counter: 8 });

  const notes = addNote(addNote([], first), other);
  assert.deepEqual(notes, [first, other]);
  assert.deepEqual(addNote(notes, replaced), [other, replaced]);
});

test("removeNote drops exactly one commitment", () => {
  const first = stored();
  const other = stored(SEALED, "cd".repeat(32));
  assert.deepEqual(removeNote([first, other], first.commitment), [other]);
  assert.deepEqual(removeNote([first, other], "ef".repeat(32)), [first, other]);
});

test("saveNotes surfaces storage failures instead of swallowing them", () => {
  const full: NoteStorage = {
    getItem: () => null,
    setItem: () => {
      throw new Error("quota exceeded");
    },
  };
  assert.throws(() => saveNotes([stored()], full), /quota exceeded/);
});
