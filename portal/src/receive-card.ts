/**
 * A signed receive card: where to pay, who to pay, and the signature tying
 * them together.
 *
 * The card is what one person hands another so a send needs no 130-character
 * key pasted by hand. It is decoded strictly - unknown or missing fields are
 * rejected - and the signature is checked by the wasm verifier, never here.
 */

import { count, exact, malformed, object, text } from "./json.ts";

export type ReceiveCard = {
  address: { view_pk: string; spend_pk: string };
  /** The issuer's @handle, without the `@`, when the card names one. */
  handle: string | null;
  /** Seconds since the epoch, so an old card is recognisable. */
  issued: number;
  /** ML-DSA-65 key and signature: hex, checked by `verifyReceive`. */
  verifying_key: string;
  signature: string;
};

const HEX = /^([0-9a-f]{2})+$/;
const HANDLE = /^[a-z][a-z0-9_]{2,19}$/;

function hex(value: unknown, path: string): string {
  const raw = text(value, path).toLowerCase();
  if (!HEX.test(raw)) malformed(path, "an even-length hex string");
  return raw;
}

/** Strictly decodes one card from the text a sender pasted. */
export function decodeReceiveCard(raw: string): ReceiveCard {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    malformed("receive card", "JSON");
  }
  const card = object(parsed, "receive card");
  const fields = ["address", "issued", "signature", "verifying_key"];
  if (card.handle !== undefined) fields.push("handle");
  exact(card, "receive card", fields);
  const address = object(card.address, "receive card.address");
  exact(address, "receive card.address", ["spend_pk", "view_pk"]);
  let handle: string | null = null;
  if (card.handle !== undefined && card.handle !== null) {
    const value = text(card.handle, "receive card.handle");
    if (!HANDLE.test(value)) {
      malformed("receive card.handle", "3-20 lowercase letters, digits or _");
    }
    handle = value;
  }
  return {
    address: {
      view_pk: hex(address.view_pk, "receive card.address.view_pk"),
      spend_pk: hex(address.spend_pk, "receive card.address.spend_pk"),
    },
    handle,
    issued: count(card.issued, "receive card.issued"),
    verifying_key: hex(card.verifying_key, "receive card.verifying_key"),
    signature: hex(card.signature, "receive card.signature"),
  };
}

/** The card as canonical text: what a QR or a copy control carries. */
export function encodeReceiveCard(card: ReceiveCard): string {
  return JSON.stringify(card);
}
