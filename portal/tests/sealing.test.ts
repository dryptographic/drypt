/**
 * Sealing helpers: the random request fields the in-page wallet needs and the
 * strict decoders for its JSON answers.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  addressOf,
  answer,
  openedNote,
  randomCounter,
  randomHex,
  sealedOutput,
} from "../src/sealing.ts";

const ADDRESS = JSON.stringify({ view_pk: "0a0b", spend_pk: "0c0d" });
const OUTPUT = JSON.stringify({
  output: {
    envelope: { view_ct: "aa", spend_ct: "bb", counter: 3 },
    payload: "cc",
    commitment: "dd",
  },
});
const NOTE = JSON.stringify({
  note: {
    amount: "1000",
    rho: "01",
    asset: "02",
    owner: "03",
    commitment: "04",
    nullifier: "05",
  },
});

test("a wallet answer unwraps, and its error field becomes an exception", () => {
  assert.deepEqual(answer(JSON.stringify({ note: 1 })), { note: 1 });
  assert.throws(() => answer(JSON.stringify({ error: "no such note" })), /no such note/);
  assert.throws(() => answer("{"), /malformed answer/);
});

test("the decoders read exactly the fields they promise", () => {
  assert.deepEqual(addressOf(ADDRESS), { view_pk: "0a0b", spend_pk: "0c0d" });

  const note = openedNote(NOTE);
  assert.equal(note.amount, "1000");
  assert.equal(note.commitment, "04");
  assert.equal(note.nullifier, "05");
  assert.equal(note.asset, "02");

  assert.deepEqual(sealedOutput(OUTPUT), {
    envelope: { view_ct: "aa", spend_ct: "bb", counter: 3 },
    payload: "cc",
    commitment: "dd",
  });
});

test("a shape with a missing, extra or mistyped field is rejected", () => {
  const extra = { ...JSON.parse(ADDRESS), extra: 1 };
  assert.throws(() => addressOf(JSON.stringify(extra)), /Malformed/);

  const missing = JSON.parse(OUTPUT);
  delete missing.output.commitment;
  assert.throws(() => sealedOutput(JSON.stringify(missing)), /Malformed/);

  const fractional = JSON.parse(OUTPUT);
  fractional.output.envelope.counter = 1.5;
  assert.throws(() => sealedOutput(JSON.stringify(fractional)), /Malformed/);

  const negative = JSON.parse(OUTPUT);
  negative.output.envelope.counter = -1;
  assert.throws(() => sealedOutput(JSON.stringify(negative)), /Malformed/);
});

test("random request material is hex and a counter stays exactly representable", () => {
  assert.match(randomHex(32), /^[0-9a-f]{64}$/);
  assert.match(randomHex(1), /^[0-9a-f]{2}$/);
  assert.notEqual(randomHex(32), randomHex(32));

  for (let draw = 0; draw < 64; draw += 1) {
    const counter = randomCounter();
    assert.ok(Number.isSafeInteger(counter) && counter >= 0 && counter < 2 ** 32);
  }
});
