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

async function market(overrides: Parameters<typeof routes>[0]): Promise<string> {
  const dom = install();
  try {
    dom.serve(routes(overrides));
    const root = dom.document.createElement("div");
    mountTrade(root as unknown as HTMLElement);
    await dom.flush();
    return root.textContent ?? "";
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
