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

import { NODE_API } from "../src/rpc.ts";
import {
  PROTOCOL_VERSION,
  assetRequest,
  assetsRequest,
  blockRequest,
  blocksRequest,
  decodeResponse,
  draftRequest,
  encodeRequest,
  noteRequest,
  nullifierRequest,
  poolsRequest,
  seriesRequest,
  statusRequest,
  submitRequest,
} from "../src/wire.ts";

type Fixture = {
  protocol: string;
  api_level: number;
  requests: Record<string, unknown>;
  responses: Record<string, unknown>;
};

const fixture: Fixture = JSON.parse(
  readFileSync(new URL("../../crates/drypt-rpc/tests/fixtures/wire.json", import.meta.url), "utf8"),
);

test("request builders match the Rust contract", () => {
  assert.deepEqual(JSON.parse(encodeRequest(statusRequest())), fixture.requests.status);
  assert.deepEqual(JSON.parse(encodeRequest(noteRequest("00ff"))), fixture.requests.note);
  assert.deepEqual(JSON.parse(encodeRequest(blockRequest(2))), fixture.requests.block);
  assert.deepEqual(
    JSON.parse(encodeRequest(blocksRequest(1, 10))),
    fixture.requests.blocks,
  );
  assert.deepEqual(
    JSON.parse(encodeRequest(nullifierRequest("22".repeat(32)))),
    fixture.requests.nullifier,
  );
  assert.deepEqual(JSON.parse(encodeRequest(seriesRequest())), fixture.requests.series);
  assert.deepEqual(JSON.parse(encodeRequest(assetsRequest())), fixture.requests.assets);
  assert.deepEqual(JSON.parse(encodeRequest(poolsRequest())), fixture.requests.pools);
  assert.deepEqual(
    JSON.parse(encodeRequest(assetRequest("00".repeat(32)))),
    fixture.requests.asset,
  );
  assert.deepEqual(
    JSON.parse(encodeRequest(draftRequest(["11".repeat(32)], ["22".repeat(32)], ["33".repeat(4)], ["44".repeat(5)]))),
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
  assert.equal(PROTOCOL_VERSION, fixture.protocol);
});

test("the portal needs the API level the contract advertises", () => {
  assert.equal(NODE_API, fixture.api_level);
});

test("a missing note, block or asset is a valid null answer", () => {
  assert.deepEqual(decodeResponse({ note: null }), { note: null });
  assert.deepEqual(decodeResponse({ block: null }), { block: null });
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
    ["a finalized height as a string", { status: { ...status, finalized_height: "6" } }],
    ["a counter as a string", { status: { ...status, height: "7" } }],
    ["a fractional counter", { status: { ...status, height: 7.5 } }],
    ["a negative counter", { status: { ...status, notes: -1 } }],
    ["a note that is not an object", { note: "aa" }],
    ["an asset list that is not an array", { assets: {} }],
    ["an asset with a numeric minted total", { asset: { id: "00", name: "D", symbol: "D", decimals: 0, minted: 42 } }],
    ["an asset missing a symbol", { asset: { id: "00", name: "D", decimals: 0, minted: "1" } }],
    ["an asset with a fractional decimals field", { asset: { id: "00", name: "D", symbol: "D", decimals: 1.5, minted: "1" } }],
    ["a negative note index", { note: { commitment: "aa", index: -1 } }],
    ["a block with a missing prev", { block: { height: 1, id: "aa", notes_root: "bb", nullifier_root: "cc", notes: [], nullifiers: [] } }],
    ["a block whose note list is not an array", { block: { height: 1, id: "aa", prev: "bb", notes_root: "cc", nullifier_root: "dd", notes: "ee", nullifiers: [] } }],
    ["a block whose note is not a string", { block: { height: 1, id: "aa", prev: "bb", notes_root: "cc", nullifier_root: "dd", notes: [7], nullifiers: [] } }],
    ["a block window without a tip", { blocks: { from: 1, blocks: [] } }],
    ["a block window whose list is not an array", { blocks: { from: 1, tip: 1, blocks: {} } }],
    ["a block head with a negative height", { blocks: { from: 1, tip: 1, blocks: [{ height: -1, id: "aa", notes: 0, nullifiers: 0, observed_at: null }] } }],
    ["a block head with a string time", { blocks: { from: 1, tip: 1, blocks: [{ height: 1, id: "aa", notes: 0, nullifiers: 0, observed_at: "now" }] } }],
    ["a block head missing its time", { blocks: { from: 1, tip: 1, blocks: [{ height: 1, id: "aa", notes: 0, nullifiers: 0 }] } }],
    ["a series that is not an array", { series: {} }],
    ["a series point with a numeric minted total", { series: [{ id: "ab", symbol: "S", decimals: 0, points: [{ height: 1, observed_at: null, minted: 5 }] }] }],
    ["a series missing its decimals", { series: [{ id: "ab", symbol: "S", points: [] }] }],
    ["a nullifier status that is not a boolean", { nullifier: { nullifier: "22", spent: "yes" } }],
    ["a nullifier status missing the nullifier", { nullifier: { spent: true } }],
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
