import { test } from "node:test";
import assert from "node:assert/strict";

import { encodeQr, qrPath } from "../src/qr.ts";

test("a mint link fits a readable code", () => {
  const text = `drypt://asset/${"ab".repeat(32)}`;
  const code = encodeQr(text, "H");
  assert.equal(code.size, code.version * 4 + 17);
  assert.ok(code.version >= 1 && code.version <= 10, `version ${code.version}`);

  // Every finder pattern is a dark border, a light ring, a dark 3x3 core.
  for (const [ox, oy] of [
    [0, 0],
    [code.size - 7, 0],
    [0, code.size - 7],
  ]) {
    assert.equal(code.modules[oy][ox], true);
    assert.equal(code.modules[oy + 1][ox + 1], false);
    assert.equal(code.modules[oy + 3][ox + 3], true);
  }
  // The timing line alternates between the finders.
  for (let i = 8; i < code.size - 8; i += 1) {
    assert.equal(code.modules[6][i], i % 2 === 0, `timing at ${i}`);
  }
});

test("capacity picks the smallest version", () => {
  assert.equal(encodeQr("a".repeat(14), "M").version, 1);
  assert.equal(encodeQr("a".repeat(15), "M").version, 2);
  assert.throws(() => encodeQr("a".repeat(214), "M"));
});

test("the same input always yields the same matrix", () => {
  const a = encodeQr("drypt://asset/00", "M");
  const b = encodeQr("drypt://asset/00", "M");
  assert.deepEqual(a, b);
  assert.ok(qrPath(a).startsWith("M"));
});

test("H trades capacity for a mark-safe code", () => {
  const text = `drypt://asset/${"00".repeat(32)}`;
  assert.ok(encodeQr(text, "H").version >= encodeQr(text, "M").version);
});

test("multi-byte text is encoded as UTF-8 bytes", () => {
  // "é" is two bytes: 14 one-byte chars fit v1-M, but 28 bytes need v3.
  assert.equal(encodeQr("a".repeat(14), "M").version, 1);
  assert.equal(encodeQr("é".repeat(14), "M").version, 3);
});
