/**
 * Strict decoders for the `/vault` and `/amm` sandboxes.
 *
 * These shapes are served by `drypt serve` (crates/drypt-cli), not by
 * `drypt-rpc`, so they have no Rust-rendered fixture: the cases below are the
 * exact JSON the handlers emit, including their nullable fields.
 *
 * Run with `pnpm -C portal test`.
 */

import assert from "node:assert/strict";
import test from "node:test";

import { decodeAmmState, decodeVaultState } from "../src/sandbox.ts";

const vaultState = {
  vault: { collateral: "200000000000000000000", debt: "100000000000000000000" },
  ratio: "2000000000000000000",
  pool: { stable: "50000000000000000000", collateral: "0" },
  pool_share: { stable: "50000000000000000000", collateral: "0" },
  total_debt: "100000000000000000000",
  total_collateral: "200000000000000000000",
  price: "1000000000000000000",
  event: "opened vault 1",
  error: null,
};

const ammState = {
  pool: { a: "101000000000000000000", b: "99012841965602938702", shares: "100000000000000000000" },
  price: "980324000000000000",
  event: "swapped 1 A for 0.98 B (fee 0.003)",
  error: null,
};

test("vault state decodes exactly the handler's shape", () => {
  assert.deepEqual(decodeVaultState(vaultState), vaultState);
});

test("vault state accepts every nullable field as null", () => {
  const empty = {
    vault: null,
    ratio: null,
    pool: { stable: "0", collateral: "0" },
    pool_share: null,
    total_debt: "0",
    total_collateral: "0",
    price: "1000000000000000000",
    event: null,
    error: null,
  };
  assert.deepEqual(decodeVaultState(empty), empty);
});

test("vault state decodes an error answer", () => {
  const refused = { ...vaultState, event: null, error: "undercollateralized" };
  assert.deepEqual(decodeVaultState(refused), refused);
});

test("pool state decodes exactly the handler's shape", () => {
  assert.deepEqual(decodeAmmState(ammState), ammState);
});

test("pool state accepts an empty pool", () => {
  const empty = {
    pool: { a: "0", b: "0", shares: "0" },
    price: null,
    event: null,
    error: null,
  };
  assert.deepEqual(decodeAmmState(empty), empty);
});

test("vault decoder rejects anything off-shape", () => {
  const cases: [string, unknown][] = [
    ["null", null],
    ["an array", []],
    ["an empty object", {}],
    ["a missing field", { ...vaultState, price: undefined }],
    ["an extra field", { ...vaultState, surprise: 1 }],
    ["a vault without debt", { ...vaultState, vault: { collateral: "1" } }],
    ["a vault with an extra field", { ...vaultState, vault: { ...vaultState.vault, owner: "1" } }],
    ["a negative amount", { ...vaultState, total_debt: "-1" }],
    ["a fractional amount", { ...vaultState, price: "1.5" }],
    ["an amount with leading zeros", { ...vaultState, price: "01" }],
    ["a numeric amount", { ...vaultState, price: 1 }],
    ["a pool share that is a string", { ...vaultState, pool_share: "1" }],
    ["an event that is a number", { ...vaultState, event: 1 }],
  ];
  for (const [name, value] of cases) {
    assert.throws(() => decodeVaultState(value), Error, name);
  }
});

test("pool decoder rejects anything off-shape", () => {
  const cases: [string, unknown][] = [
    ["null", null],
    ["an empty object", {}],
    ["a missing field", { ...ammState, price: undefined }],
    ["an extra field", { ...ammState, surprise: 1 }],
    ["a pool without shares", { ...ammState, pool: { a: "1", b: "1" } }],
    ["a price that is not canonical", { ...ammState, price: "1e18" }],
    ["an error that is not a string", { ...ammState, error: { message: "x" } }],
  ];
  for (const [name, value] of cases) {
    assert.throws(() => decodeAmmState(value), Error, name);
  }
});
