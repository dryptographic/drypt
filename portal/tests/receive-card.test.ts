/**
 * The signed receive card: strict field-by-field decode of the text a sender
 * pastes. The signature itself is checked by the wasm verifier, covered in
 * scripts/check-wasm.mjs; here the shape is what is on trial.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import { decodeReceiveCard, encodeReceiveCard } from "../src/receive-card.ts";

const CARD = {
  address: { view_pk: "ab".repeat(32), spend_pk: "cd".repeat(32) },
  handle: "alice",
  issued: 1_700_000_000,
  verifying_key: "03".repeat(1952),
  signature: "04".repeat(3309),
};

const TEXT = JSON.stringify(CARD);

test("a signed card decodes and re-encodes canonically", () => {
  assert.deepEqual(decodeReceiveCard(TEXT), CARD);
  assert.equal(encodeReceiveCard(decodeReceiveCard(TEXT)), TEXT);
});

test("a card without a handle is valid", () => {
  const { handle, ...rest } = CARD;
  void handle;
  assert.deepEqual(decodeReceiveCard(JSON.stringify(rest)), { ...rest, handle: null });
  assert.deepEqual(
    decodeReceiveCard(JSON.stringify({ ...CARD, handle: null })),
    { ...CARD, handle: null },
  );
});

test("missing, unknown or mistyped fields are rejected", () => {
  for (const field of ["address", "issued", "signature", "verifying_key"]) {
    const copy: Record<string, unknown> = { ...CARD };
    delete copy[field];
    assert.throws(() => decodeReceiveCard(JSON.stringify(copy)), field);
  }
  const bad: unknown[] = [
    { ...CARD, extra: 1 },
    { ...CARD, issued: 1.5 },
    { ...CARD, issued: -1 },
    { ...CARD, issued: "1700000000" },
    { ...CARD, handle: "Alice" },
    { ...CARD, handle: "a" },
    { ...CARD, verifying_key: "zz" },
    { ...CARD, address: { ...CARD.address, view_pk: "xyz" } },
    { ...CARD, address: { ...CARD.address, extra: "00" } },
  ];
  for (const value of bad) {
    assert.throws(() => decodeReceiveCard(JSON.stringify(value)), JSON.stringify(value).slice(0, 60));
  }
  assert.throws(() => decodeReceiveCard("{"), "not JSON");
});

test("a tampered address or signature fixture is refused", () => {
  // A different address is still shape-valid, but it is no longer the card
  // that was signed: the wasm verifier refuses it (scripts/check-wasm.mjs).
  const tamperedAddress = TEXT.replace(CARD.address.view_pk, "09".repeat(32));
  assert.notEqual(encodeReceiveCard(decodeReceiveCard(tamperedAddress)), TEXT);

  // A signature that is not hex, or is truncated to an odd length, never decodes.
  assert.throws(() => decodeReceiveCard(TEXT.replace(CARD.signature, "zz")));
  assert.throws(() => decodeReceiveCard(TEXT.replace(CARD.signature, CARD.signature.slice(1))));
});
