import assert from "node:assert/strict";
import test from "node:test";

import { GLOSSARY } from "../src/glossary.ts";
import { MOLECULES } from "../src/molecules.ts";
import { mountLearn } from "../src/screens/learn.ts";
import { install } from "./dom.ts";

test("Learn is the whole reference: every molecule, every pool, every word", () => {
  const harness = install();
  try {
    const root = harness.document.createElement("div");
    harness.document.body.append(root);
    const stop = mountLearn(root as unknown as HTMLElement);
    try {
      // The primer names each image beside its product word, never merged
      // into it: the image, the term and the line are separate elements, and
      // every row carries its own drawn glyph.
      const primer = root.querySelector("#learn-primer");
      assert.ok(primer, "the primer is on the page");
      const rows = [...(primer.querySelectorAll(".wl-molecule") ?? [])];
      assert.equal(rows.length, MOLECULES.length, "one row per molecule");
      for (const [index, molecule] of MOLECULES.entries()) {
        const row = rows[index];
        assert.ok(row, `row: ${molecule.term}`);
        assert.equal(row.querySelector(".wl-molecule-image")?.textContent, molecule.image, `image: ${molecule.image}`);
        assert.equal(row.querySelector(".wl-molecule-term")?.textContent, molecule.term, `term: ${molecule.term}`);
        assert.equal(row.querySelector("dd")?.textContent, molecule.line, `line: ${molecule.term}`);
        assert.ok(row.querySelector("svg.molecule-glyph"), `glyph: ${molecule.term}`);
      }

      // The three pools are compared, not conflated.
      const pools = root.querySelector("#learn-pools");
      assert.ok(pools, "the pools section is on the page");
      const poolsText = (pools.textContent ?? "").toLowerCase();
      for (const word of ["stability pool", "market pool", "staking"]) {
        assert.ok(poolsText.includes(word), `pools: ${word}`);
      }

      // The glossary is the shared one, in full.
      const glossary = root.querySelector("#learn-glossary");
      assert.ok(glossary, "the glossary is on the page");
      for (const entry of GLOSSARY) {
        assert.ok(glossary.textContent?.includes(entry.term), `glossary: ${entry.term}`);
      }
    } finally {
      stop();
    }
  } finally {
    harness.cleanup();
  }
});
