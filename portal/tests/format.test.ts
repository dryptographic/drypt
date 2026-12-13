/**
 * The shared WAD math every screen depends on. Run with `pnpm -C portal test`
 * (Node's built-in runner; no test dependencies).
 */

import assert from "node:assert/strict";
import test from "node:test";

import { formatPercent, formatUnits, formatWad, parseWad, shortHex } from "../src/format.ts";

const WAD = 10n ** 18n;
const MAX_WAD = (1n << 128n) - 1n;

test("parseWad accepts whole and fractional decimals", () => {
  assert.equal(parseWad("0"), "0");
  assert.equal(parseWad("1"), WAD.toString());
  assert.equal(parseWad("12.5"), (12n * WAD + WAD / 2n).toString());
  assert.equal(parseWad("0.000000000000000001"), "1");
  assert.equal(parseWad(" 7 "), (7n * WAD).toString());
});

test("parseWad rejects malformed or out-of-range input", () => {
  for (const bad of ["", ".5", "1.", "1.5.5", "-1", "1e3", "0x10", "1,000", "1.0000000000000000001"]) {
    assert.equal(parseWad(bad), null, bad);
  }
  // The string is decimal tokens, so the boundary is floor(MAX_WAD / WAD).
  const wholeMax = MAX_WAD / WAD;
  assert.equal(parseWad(wholeMax.toString()), (wholeMax * WAD).toString());
  assert.equal(parseWad((wholeMax + 1n).toString()), null);
  assert.equal(parseWad(MAX_WAD.toString()), null);
});

test("formatWad renders exactly", () => {
  assert.equal(formatWad(0), "0");
  assert.equal(formatWad(WAD), "1");
  assert.equal(formatWad(WAD + WAD / 2n), "1.5");
  assert.equal(formatWad(1), "0.000000000000000001");
  assert.equal(formatWad(WAD / 10n), "0.1");
  assert.equal(formatWad(WAD + 1n), "1.000000000000000001");
});

test("formatWad and parseWad round-trip", () => {
  for (const value of [0n, 1n, 999n, WAD - 1n, WAD, WAD + 1n, MAX_WAD]) {
    assert.equal(parseWad(formatWad(value)), value.toString(), value.toString());
  }
});

test("formatUnits renders an asset's own decimals", () => {
  assert.equal(formatUnits(0, 6), "0");
  assert.equal(formatUnits(1, 6), "0.000001");
  assert.equal(formatUnits(1_234_567n, 6), "1.234567");
  assert.equal(formatUnits(1_000_000n, 6), "1");
  assert.equal(formatUnits(10n ** 18n, 18), "1");
  assert.equal(formatUnits(42, 0), "42");
  // Trailing zeros go, leading ones stay.
  assert.equal(formatUnits(1_500_000n, 6), "1.5");
  assert.equal(formatUnits(100_010n, 6), "0.10001");
});

test("formatPercent is basis-point exact", () => {
  assert.equal(formatPercent(null), "n/a");
  assert.equal(formatPercent("0"), "0.00%");
  assert.equal(formatPercent(WAD.toString()), "100.00%");
  assert.equal(formatPercent((3n * WAD / 2n).toString()), "150.00%");
  assert.equal(formatPercent((WAD * 7n / 6n).toString()), "116.66%");
});

test("shortHex only shortens what needs it", () => {
  const tx = "a".repeat(64);
  assert.equal(shortHex("abcd"), "abcd");
  assert.equal(shortHex(tx), `${"a".repeat(10)}…${"a".repeat(6)}`);
  assert.equal(shortHex(tx, 4, 4), "aaaa…aaaa");
});
