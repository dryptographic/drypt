/**
 * The wallet's watch lifecycle in the DOM: a saved view key never re-enters
 * the page, and "Forget saved watch" really forgets it.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import { releaseCustody } from "../src/custody.ts";
import { mountWallet } from "../src/screens/wallet.ts";
import { loadWatchAccount, saveWatchAccount } from "../src/watch.ts";
import { install } from "./dom.ts";

const WATCH = {
  view_key: "ab".repeat(64),
  address: { view_pk: "cd".repeat(32), spend_pk: "ef".repeat(32) },
};

const ASSETS = { assets: [] };

function buttons(root: HTMLElement): HTMLButtonElement[] {
  return [...root.querySelectorAll("button")] as HTMLButtonElement[];
}

test("a saved watch key stays off the page and can be forgotten", async () => {
  const dom = install();
  try {
    releaseCustody();
    saveWatchAccount(WATCH);
    dom.serve({
      "/rpc": (body) =>
        (body as { method?: string }).method === "assets" ? { json: ASSETS } : undefined,
    });
    const root = dom.document.createElement("div") as unknown as HTMLElement;
    mountWallet(root);
    await dom.flush();

    const text = root.textContent ?? "";
    assert.ok(!text.includes(WATCH.view_key), "the saved view key is never rendered");

    const address = root.querySelector('input[name="watch-address"]') as HTMLInputElement;
    assert.equal(address.value, JSON.stringify(WATCH.address), "the public address is prefilled");
    const key = root.querySelector('input[name="view-key"]') as HTMLInputElement;
    assert.equal(key.value, "", "the key field starts empty");
    assert.match(key.placeholder, /saved view key/);

    const forget = buttons(root).find((button) => button.textContent === "Forget saved watch");
    assert.ok(forget, "the forget control exists when a watch is saved");
    assert.equal(forget.hidden, false);
    forget.click();
    await dom.flush();

    assert.equal(loadWatchAccount(), null, "forgetting clears the saved watch");
  } finally {
    dom.cleanup();
  }
});
