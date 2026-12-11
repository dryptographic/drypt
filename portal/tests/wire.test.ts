/**
 * The TS mirror against the fixture rendered by the Rust contract.
 *
 * Run with `pnpm -C portal test`. Regenerate the fixture after an intentional
 * contract change with
 * `DRYPT_UPDATE_WIRE_FIXTURES=1 cargo test -p drypt-rpc --test wire_fixture`.
 */

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import {
  assetRequest,
  assetsRequest,
  decodeResponse,
  draftRequest,
  encodeRequest,
  noteRequest,
  statusRequest,
  submitRequest,
} from "../src/wire.ts";

type Fixture = {
  protocol: string;
  requests: Record<string, unknown>;
  responses: Record<string, unknown>;
};

const fixture: Fixture = JSON.parse(
  readFileSync(new URL("../../crates/drypt-rpc/tests/fixtures/wire.json", import.meta.url), "utf8"),
);

test("request builders match the Rust contract", () => {
  assert.deepEqual(JSON.parse(encodeRequest(statusRequest())), fixture.requests.status);
  assert.deepEqual(JSON.parse(encodeRequest(noteRequest("00ff"))), fixture.requests.note);
  assert.deepEqual(JSON.parse(encodeRequest(assetsRequest())), fixture.requests.assets);
  assert.deepEqual(
    JSON.parse(encodeRequest(assetRequest("00".repeat(32)))),
    fixture.requests.asset,
  );
  assert.deepEqual(
    JSON.parse(encodeRequest(draftRequest(["11".repeat(32)], ["22".repeat(32)]))),
    fixture.requests.draft,
  );
  assert.deepEqual(JSON.parse(encodeRequest(submitRequest("0102"))), fixture.requests.submit);
});

test("every response variant decodes to exactly the contract's fields", () => {
  for (const [name, value] of Object.entries(fixture.responses)) {
    assert.deepEqual(decodeResponse(value), value, name);
  }
});

test("the portal speaks the contract's protocol version", () => {
  const response = decodeResponse(fixture.responses.status);
  assert.ok("status" in response);
  assert.equal(response.status.protocol, fixture.protocol);
});

test("a missing note or asset is a valid null answer", () => {
  assert.deepEqual(decodeResponse({ note: null }), { note: null });
  assert.deepEqual(decodeResponse({ asset: null }), { asset: null });
});

test("the decoder rejects anything off-contract", () => {
  const { status } = fixture.responses.status as { status: Record<string, unknown> };
  const cases: [string, unknown][] = [
    ["null", null],
    ["an array", []],
    ["an empty object", {}],
    ["two variants at once", { status, note: null }],
    ["an unknown variant", { teleport: null }],
    ["a missing field", { status: { ...status, tip: undefined } }],
    ["an extra field", { status: { ...status, surprise: 1 } }],
    ["a counter as a string", { status: { ...status, height: "7" } }],
    ["a fractional counter", { status: { ...status, height: 7.5 } }],
    ["a negative counter", { status: { ...status, notes: -1 } }],
    ["a note that is not an object", { note: "aa" }],
    ["an asset list that is not an array", { assets: {} }],
    ["an asset with a numeric minted total", { asset: { id: "00", name: "D", symbol: "D", decimals: 0, minted: 42 } }],
    ["an asset missing a symbol", { asset: { id: "00", name: "D", decimals: 0, minted: "1" } }],
    ["an asset with a fractional decimals field", { asset: { id: "00", name: "D", symbol: "D", decimals: 1.5, minted: "1" } }],
    ["a negative note index", { note: { commitment: "aa", index: -1 } }],
    ["a block id that is not a string", { submitted: { block_id: 7 } }],
    ["a drafted block without a height", { drafted: { block: "00" } }],
    ["a drafted height that is negative", { drafted: { block: "00", height: -1 } }],
    ["a drafted block that is not a string", { drafted: { block: 7, height: 1 } }],
    ["an error code that is not an integer", { error: { code: 1.5, message: "x" } }],
    ["an error without a message", { error: { code: 1 } }],
  ];
  for (const [name, value] of cases) {
    assert.throws(() => decodeResponse(value), Error, name);
  }
});
