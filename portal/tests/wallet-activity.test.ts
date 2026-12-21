/**
 * The Wallet while locked and once a session arrives: a locked page shows
 * only the unlock card, the activity list is part of the wallet, and the
 * people directory is only asked for after a full unlock.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import test from "node:test";

import { releaseCustody } from "../src/custody.ts";
import { install } from "./dom.ts";

const SESSION_URL = new URL("../src/session.ts", import.meta.url).href;

// The real session module derives keys in wasm, which this runner has no
// bundle for. A tiny in-memory session with the same exports lets the screen
// see a locked page and then an unlocked one, with no production seam.
const FAKE_SESSION = `
let current = null;
const listeners = new Set();
export function walletSession() { return current; }
export function subscribeSession(listener) { listeners.add(listener); return () => listeners.delete(listener); }
export function lockSession() { if (!current) return; current = null; for (const listener of listeners) listener(null); }
export async function unlockSession() { return null; }
export async function unlockWatchSession() { return null; }
export function __setSession(session) { current = session; for (const listener of listeners) listener(session); }
`;

registerHooks({
  load(url, context, nextLoad) {
    if (url === SESSION_URL) {
      return { format: "module", shortCircuit: true, source: FAKE_SESSION };
    }
    return nextLoad(url, context);
  },
});

const ADDRESS = { view_pk: "cd".repeat(32), spend_pk: "ef".repeat(32) };

function fakeWallet() {
  return {
    address: () => JSON.stringify(ADDRESS),
    open_note: () => "{}",
    seal_note: () => "{}",
    lock: () => {},
  };
}

/** Every element marked hidden is skipped, like a browser's own rendering. */
function visibleText(root: Element): string {
  const parts: string[] = [];
  const walk = (node: Element): void => {
    if ((node as HTMLElement).hidden) return;
    for (const child of node.children) walk(child);
    if (node.children.length === 0) {
      const text = node.textContent ?? "";
      if (text.trim()) parts.push(text);
    }
  };
  walk(root);
  return parts.join(" ");
}

test("a locked wallet shows only the unlock card; unlocking mounts the activity list", async () => {
  const dom = install();
  try {
    releaseCustody();
    const asked: string[] = [];
    dom.serve({
      "/rpc": (body) => {
        const method = (body as { method?: string }).method;
        if (method === "assets") return { json: { assets: [] } };
        return undefined;
      },
      "/directory": () => {
        asked.push("directory");
        return { json: { handles: [] } };
      },
    });
    const session = (await import("../src/session.ts")) as unknown as {
      __setSession: (session: unknown) => void;
    };
    const { mountWallet } = await import("../src/screens/wallet.ts");
    const root = dom.document.createElement("div") as unknown as HTMLElement;
    mountWallet(root);
    await dom.flush();

    const locked = visibleText(root);
    assert.match(locked, /Unlock your wallet/);
    assert.doesNotMatch(locked, /Recent activity/, "nothing below the unlock card while locked");
    assert.doesNotMatch(locked, /Holdings/, "the money cards wait for an unlock");
    assert.deepEqual(asked, [], "the directory is not asked for while locked");

    session.__setSession({ mode: "full", wallet: fakeWallet(), address: ADDRESS });
    await dom.flush();

    const unlocked = visibleText(root);
    assert.match(unlocked, /Recent activity/, "the activity list is part of the wallet");
    assert.match(unlocked, /Holdings/);
    assert.deepEqual(asked, ["directory"], "the directory loads once the wallet is unlocked");

    session.__setSession(null);
    await dom.flush();
    assert.doesNotMatch(visibleText(root), /Recent activity/, "locking hides the money again");
  } finally {
    dom.cleanup();
  }
});
