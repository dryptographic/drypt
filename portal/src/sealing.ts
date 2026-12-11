/**
 * Sealing helpers over the in-page wasm wallet.
 *
 * `WasmWallet` speaks JSON: these are the random request fields it needs and
 * the strict decoders for its answers, shared by the Wallet and Assets
 * screens so both read one contract.
 */

import { count, exact, object, text, wad } from "./json.ts";

export type Address = { view_pk: string; spend_pk: string };

export type SealedOutput = {
  envelope: { view_ct: string; spend_ct: string; counter: number };
  payload: string;
  commitment: string;
};

export type OpenedNote = {
  amount: string;
  commitment: string;
  nullifier: string;
  asset: string;
};

/** Random bytes as lowercase hex: a fresh rho for one request. */
export function randomHex(bytes: number): string {
  const buffer = crypto.getRandomValues(new Uint8Array(bytes));
  return [...buffer].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

/**
 * A random note counter. It crosses JSON as a JavaScript number, so a 32-bit
 * draw stays exactly representable.
 */
export function randomCounter(): number {
  return crypto.getRandomValues(new Uint32Array(1))[0];
}

/** Unwraps one wallet answer, turning its `error` field into an exception. */
export function answer(raw: string): Record<string, unknown> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    throw new Error("The wallet sent a malformed answer.");
  }
  const value = object(parsed, "wallet answer");
  if ("error" in value) {
    exact(value, "wallet answer", ["error"]);
    throw new Error(text(value.error, "wallet error"));
  }
  return value;
}

export function addressOf(raw: string): Address {
  const value = answer(raw);
  exact(value, "address", ["view_pk", "spend_pk"]);
  return {
    view_pk: text(value.view_pk, "address.view_pk"),
    spend_pk: text(value.spend_pk, "address.spend_pk"),
  };
}

export function openedNote(raw: string): OpenedNote {
  const value = answer(raw);
  exact(value, "note answer", ["note"]);
  const note = object(value.note, "note");
  exact(note, "note", ["amount", "rho", "asset", "owner", "commitment", "nullifier"]);
  return {
    amount: wad(note.amount, "note.amount"),
    commitment: text(note.commitment, "note.commitment"),
    nullifier: text(note.nullifier, "note.nullifier"),
    asset: text(note.asset, "note.asset"),
  };
}

export function sealedOutput(raw: string): SealedOutput {
  const value = answer(raw);
  exact(value, "output answer", ["output"]);
  const output = object(value.output, "output");
  exact(output, "output", ["envelope", "payload", "commitment"]);
  const envelope = object(output.envelope, "output.envelope");
  exact(envelope, "output.envelope", ["view_ct", "spend_ct", "counter"]);
  return {
    envelope: {
      view_ct: text(envelope.view_ct, "output.envelope.view_ct"),
      spend_ct: text(envelope.spend_ct, "output.envelope.spend_ct"),
      counter: count(envelope.counter, "output.envelope.counter"),
    },
    payload: text(output.payload, "output.payload"),
    commitment: text(output.commitment, "output.commitment"),
  };
}
