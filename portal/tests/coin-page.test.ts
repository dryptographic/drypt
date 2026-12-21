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
const NATIVE = "00".repeat(32);

const ASSETS = {
  assets: [
    {
      id: NATIVE,
      name: "drypt",
      symbol: "drypt",
      decimals: 18,
      minted: "0",
      policy: [],
      threshold: 0,
      cap: null,
      remaining: null,
      mint_limit: null,
      renounced: false,
    },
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
        if (method === "pools") return { json: { pools: [] } };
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

test("a coin page shows the chain's pools apart from the sandbox's", async () => {
  const dom = install();
  try {
    dom.serve({
      "/rpc": (body) => {
        const method = (body as { method?: string }).method;
        if (method === "assets") return { json: ASSETS };
        if (method === "series") return { json: { series: [] } };
        if (method === "pools") {
          return {
            json: {
              pools: [
                {
                  key: "22".repeat(32),
                  pair: ["00".repeat(32), COIN],
                  venue: "00".repeat(32),
                  reserve_a: "1000000000000000000",
                  reserve_b: "2500000",
                  notes_a: 1,
                  notes_b: 1,
                },
              ],
            },
          };
        }
        return undefined;
      },
      "/amm": () => ({
        json: { pools: [], quote: null, event: null, error: null },
      }),
      "/asset": () => ({
        json: { assets: [], marks: [], event: null, error: null },
      }),
    });
    const root = dom.document.createElement("div");
    mountCoin(root as unknown as HTMLElement, COIN);
    await dom.flush();

    const text = root.textContent ?? "";
    assert.match(text, /Chain pools/);
    assert.match(text, /2\.5 TIDE/, "the coin side uses the coin's decimals");
    assert.match(text, /1 drypt/, "the other side uses its own decimals");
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
