import assert from "node:assert/strict";
import test from "node:test";

import { mountDroplet } from "../src/droplet.ts";
import { install } from "./dom.ts";

/** happy-dom has no canvas; the view must stand up without a 2d context. */
function withoutCanvas(harness: ReturnType<typeof install>): void {
  harness.window.HTMLCanvasElement.prototype.getContext = () => null;
}

test("the network view is open on mount, with no toggler", () => {
  const harness = install();
  try {
    withoutCanvas(harness);
    const host = harness.document.createElement("div");
    harness.document.body.append(host);
    const stop = mountDroplet(host as unknown as HTMLElement);
    try {
      const stage = host.querySelector(".droplet-stage");
      assert.ok(stage, "the stage is mounted");
      assert.equal(stage.hasAttribute("hidden"), false, "the stage is never hidden");
      assert.equal(host.querySelector("button"), null, "there is nothing to open or close");
      assert.equal(host.textContent?.includes("Open the network"), false);
      const summary = host.querySelector(".droplet-summary")?.textContent ?? "";
      assert.ok(summary.includes("vapour"), "the summary names the cycle");
      assert.ok(summary.includes("the aquifer is the ledger"), summary);
    } finally {
      stop();
    }
  } finally {
    harness.cleanup();
  }
});

test("reduced motion draws the five phases and the rings, still", () => {
  const harness = install();
  const original = globalThis.matchMedia;
  globalThis.matchMedia = (() => ({
    matches: true,
    media: "",
    onchange: null,
    addListener() {},
    removeListener() {},
    addEventListener() {},
    removeEventListener() {},
    dispatchEvent: () => false,
  })) as typeof globalThis.matchMedia;
  try {
    const host = harness.document.createElement("div");
    const stop = mountDroplet(host as unknown as HTMLElement);
    try {
      const svg = host.querySelector("svg.droplet-svg");
      assert.ok(svg, "the still is drawn");
      const text = svg.textContent ?? "";
      for (const phase of ["vapour", "precipitation", "seep", "aquifer", "spring"]) {
        assert.ok(text.includes(phase), `still: ${phase}`);
      }
      for (const ring of ["notes", "nullifiers", "assets · issuers"]) {
        assert.ok(text.includes(ring), `still: ${ring}`);
      }
      assert.equal(host.querySelector("canvas")?.hasAttribute("hidden"), true, "the canvas steps aside");
    } finally {
      stop();
    }
  } finally {
    if (original) globalThis.matchMedia = original;
    else delete (globalThis as { matchMedia?: unknown }).matchMedia;
    harness.cleanup();
  }
});
