import { test } from "node:test";
import assert from "node:assert/strict";

import {
  assetLink,
  assetScanText,
  inAppLink,
  normalizeAssetId,
  openMark,
  sealMark,
} from "../src/mint-mark.ts";

const ASSET = "ab".repeat(32);
const OTHER = "cd".repeat(32);

test("asset links are canonical", () => {
  assert.equal(normalizeAssetId(` ${ASSET.toUpperCase()} `), ASSET);
  assert.equal(assetLink(ASSET.toUpperCase()), `drypt://asset/${ASSET}`);
  assert.equal(inAppLink(ASSET), `#/market?asset=${ASSET}`);
  assert.throws(() => assetLink("00"));
  assert.throws(() => normalizeAssetId("zz".repeat(32)));
  // The QR carries plain text: a camera shows it, an unknown scheme is
  // rejected as unusable data.
  assert.equal(assetScanText(ASSET.toUpperCase()), `drypt asset ${ASSET}`);
  assert.ok(!assetScanText(ASSET).includes("://"));
  assert.throws(() => assetScanText("00"));
});

test("a mark seals to its asset and opens only there", async () => {
  const image = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 1, 2, 3, 4, 5]);
  const sealed = await sealMark(ASSET, image);
  assert.match(sealed, /^[0-9a-f]+$/);
  assert.ok(sealed.length > 24);

  assert.deepEqual(await openMark(ASSET, sealed), image);
  assert.equal(await openMark(OTHER, sealed), null, "another asset's key must not open it");
});

test("a malformed mark is refused, never half-opened", async () => {
  for (const bad of ["", "zz", "00".repeat(12), "00".repeat(13)]) {
    assert.equal(await openMark(ASSET, bad), null, bad);
  }
  // A flipped byte fails the GCM tag instead of returning wrong plaintext.
  const sealed = await sealMark(ASSET, new Uint8Array([1, 2, 3]));
  const flipped = `${sealed.slice(0, -2)}${sealed.endsWith("00") ? "01" : "00"}`;
  assert.equal(await openMark(ASSET, flipped), null);
});
