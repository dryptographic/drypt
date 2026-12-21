/**
 * The Market screen loads three independent sandboxes; one outage must not
 * blank the others. The stubs come from the Rust-rendered fixture, so the
 * shapes are the handlers' own.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import { mountTrade } from "../src/screens/trade.ts";
import { install, type Answer } from "./dom.ts";

const SANDBOX = JSON.parse(
  readFileSync(
    new URL("../../crates/drypt-cli/tests/fixtures/sandbox.json", import.meta.url),
    "utf8",
  ),
) as Record<string, Record<string, unknown>>;

/** A status the wave history can read without asking for blocks. */
const STATUS = {
  protocol: "drypt/1",
  version: "0.0.1",
  height: 0,
  notes: 0,
  notes_root: "00".repeat(32),
  nullifier_root: "00".repeat(32),
  tip: "00".repeat(32),
  chain_id: "drypt",
  finalized_height: null,
  finalized_block: null,
};

/** The node as the Market screen sees it, with one sandbox overridable. */
function routes(overrides: { asset?: Answer; staking?: Answer } = {}) {
  return {
    "/rpc": (body: unknown) => {
      const method = (body as { method?: string }).method;
      if (method === "status") return { json: { status: STATUS } };
      if (method === "series") return { json: { series: [] } };
      return undefined;
    },
    "/amm": () => ({ json: SANDBOX.amm.empty }),
    "/asset": () => overrides.asset ?? { json: SANDBOX.asset.registered },
    "/staking": () => overrides.staking ?? { json: SANDBOX.staking.young },
  };
}

/** Mounts the Market screen and hands the root to `inspect`, then cleans up. */
async function market<T = string>(
  overrides: Parameters<typeof routes>[0],
  inspect: (root: HTMLElement) => T = (root) => (root.textContent ?? "") as T,
): Promise<T> {
  const dom = install();
  try {
    dom.serve(routes(overrides));
    const root = dom.document.createElement("div") as unknown as HTMLElement;
    mountTrade(root);
    await dom.flush();
    return inspect(root);
  } finally {
    dom.cleanup();
  }
}

test("a staking outage leaves the minted registry standing", async () => {
  const text = await market({ staking: { status: 500, json: {} } });
  assert.match(text, /Rewards unreachable/, "the failed card names itself");
  assert.doesNotMatch(text, /Minted registry unreachable/, "the registry is untouched");
});

test("a registry outage leaves the rewards card standing", async () => {
  const text = await market({ asset: { status: 500, json: {} } });
  assert.match(text, /Minted registry unreachable/, "the failed card names itself");
  assert.doesNotMatch(text, /Rewards unreachable/, "staking is untouched");
});

test("the stake sandbox is folded away and its buttons wait for a readable state", async () => {
  await market({ staking: { status: 500, json: {} } }, (root) => {
    const disclosure = root.querySelector("details.stake-disclosure");
    assert.ok(disclosure, "the stake controls have their own disclosure");
    assert.equal((disclosure as HTMLDetailsElement).open, false, "closed by default");
    assert.equal(disclosure.querySelector("summary")?.textContent, "Stake (sandbox)");
    const buttons = [...disclosure.querySelectorAll("button")] as HTMLButtonElement[];
    const find = (label: string): HTMLButtonElement | undefined =>
      buttons.find((button) => button.textContent === label);
    for (const label of ["Freeze selected", "Claim all", "Advance"]) {
      const button = find(label);
      assert.ok(button, `${label} exists`);
      assert.equal(button.disabled, true, `${label} waits for a readable state`);
    }
    assert.ok(find("Try again"), "a failed read offers a retry")
    assert.doesNotMatch(root.textContent ?? "", /\(G0\)/, "no internal gate tag in the UI");
  });
});

test("the stake controls are enabled once the sandbox answers", async () => {
  await market({}, (root) => {
    const disclosure = root.querySelector("details.stake-disclosure");
    assert.ok(disclosure);
    const claimAll = [...disclosure.querySelectorAll("button")].find(
      (button) => button.textContent === "Claim all",
    ) as HTMLButtonElement | undefined;
    assert.ok(claimAll);
    assert.equal(claimAll.disabled, false, "claim all is usable once the lane is read");
  });
});

test("Reset pool never arms or fires without a pair", async () => {
  const dom = install();
  try {
    const ammBodies: unknown[] = [];
    const native = SANDBOX.asset.registered.assets[0];
    dom.serve({
      ...routes({}),
      // One coin in the registry: no pair can be selected.
      "/asset": () => ({
        json: { assets: [native], marks: [], event: null, error: null },
      }),
      "/amm": (body: unknown) => {
        ammBodies.push(body);
        return { json: SANDBOX.amm.empty };
      },
    });
    const root = dom.document.createElement("div") as unknown as HTMLElement;
    mountTrade(root);
    await dom.flush();
    // With one coin in the registry no pair can be selected, so the guard
    // must keep it in its innocent state and send nothing.
    const reset = [...root.querySelectorAll("button")].find(
      (button) => button.textContent === "Reset pool" || button.textContent === "erase the pool",
    ) as HTMLButtonElement | undefined;
    assert.ok(reset, "the reset control exists");
    reset.click();
    await dom.flush();
    assert.equal(reset.textContent, "Reset pool", "the guard keeps the button from arming");
    reset.click();
    await dom.flush();
    assert.equal(
      ammBodies.some((body) => (body as { action?: string }).action === "reset"),
      false,
      "no reset request was sent",
    );
  } finally {
    dom.cleanup();
  }
});
