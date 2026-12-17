import assert from "node:assert/strict";
import test from "node:test";

import { bandFor } from "../src/width.ts";

test("the shell bands meet at their thresholds", () => {
  assert.equal(bandFor(360), "narrow", "the supported floor is narrow");
  assert.equal(bandFor(640), "narrow", "the edge belongs to the smaller band");
  assert.equal(bandFor(641), "mid");
  assert.equal(bandFor(860), "mid");
  assert.equal(bandFor(861), "regular");
  assert.equal(bandFor(1240), "regular");
  assert.equal(bandFor(1241), "wide");
  assert.equal(bandFor(1440), "wide", "the layout cap is still wide");
});
