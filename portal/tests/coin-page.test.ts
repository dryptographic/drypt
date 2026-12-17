/**
 * The coin page (`#/asset/<id>`): the coin renders from the registry even when
 * a sandbox section fails, and the failed section names itself.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import { mountCoin } from "../src/screens/coin.ts";
import { install } from "./dom.ts";

const COIN = "11".repeat(32);

const ASSETS = {
  assets: [
    {
      id: COIN,
      name: "Tide",
      symbol: "TIDE",
      decimals: 6,
      minted: "2500000",
      policy: [],
      threshold: 0,
      cap: null,
      remaining: null,
      mint_limit: null,
      renounced: true,
    },
  ],
};

test("a coin page keeps the coin when only its markets fail", async () => {
  const dom = install();
  try {
    dom.serve({
      "/rpc": (body) => {
        const method = (body as { method?: string }).method;
        if (method === "assets") return { json: ASSETS };
        if (method === "series") return { json: { series: [] } };
        return undefined;
      },
      // The sandbox is down; the registry and the coin page are not.
      "/amm": () => ({ status: 500, json: {} }),
    });
    const root = dom.document.createElement("div");
    mountCoin(root as unknown as HTMLElement, COIN);
    await dom.flush();

    const text = root.textContent ?? "";
    assert.match(text, /Tide/, "the coin itself still renders");
    assert.match(text, /renounced: supply is final/);
    assert.match(text, /Markets unreachable/, "the failed section names itself");
    assert.match(text, /No supply history for this coin yet/);
  } finally {
    dom.cleanup();
  }
});

test("an unknown coin says so instead of rendering an empty page", async () => {
  const dom = install();
  try {
    dom.serve({
      "/rpc": (body) => {
        const method = (body as { method?: string }).method;
        if (method === "assets") return { json: { assets: [] } };
        return undefined;
      },
    });
    const root = dom.document.createElement("div");
    mountCoin(root as unknown as HTMLElement, COIN);
    await dom.flush();

    assert.match(root.textContent ?? "", /No such coin/);
  } finally {
    dom.cleanup();
  }
});
