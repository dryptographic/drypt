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
        assert.equal(row.querySelector(".wl-molecule-line")?.textContent, molecule.line, `line: ${molecule.term}`);
        assert.ok(row.querySelector("svg.molecule-glyph"), `glyph: ${molecule.term}`);
      }

      // Every card opens its long form, and closing returns to the card.
      const first = rows[0] as HTMLElement;
      first.click();
      const dialog = primer.querySelector<HTMLDialogElement>("dialog.wl-dialog");
      assert.ok(dialog, "the primer carries its dialog");
      assert.equal(dialog.open, true, "the dialog is open");
      assert.equal(dialog.querySelector("#wl-dialog-term")?.textContent, MOLECULES[0].term);
      assert.equal(dialog.querySelector(".wl-dialog-depth")?.textContent, MOLECULES[0].depth);
      assert.ok((MOLECULES[0].depth ?? "").length > (MOLECULES[0].line ?? "").length, "the detail is deeper than the line");
      dialog.querySelector<HTMLButtonElement>("button")?.click();
      assert.equal(dialog.open, false, "the dialog closes");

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
      const cells = [...(glossary.querySelectorAll(".wl-term") ?? [])];
      assert.equal(cells.length, GLOSSARY.length, "one engraved cell per word");
      for (const [index, entry] of GLOSSARY.entries()) {
        assert.ok(glossary.textContent?.includes(entry.term), `glossary: ${entry.term}`);
        assert.equal(cells[index]?.querySelector("dt")?.textContent, entry.term, `term: ${entry.term}`);
        assert.equal(cells[index]?.querySelector("dd")?.textContent, entry.definition, `definition: ${entry.term}`);
      }
    } finally {
      stop();
    }
  } finally {
    harness.cleanup();
  }
});
