/**
 * The Settings screen: the recovery kit can be restored from Settings, the
 * passphrase can be changed, and no control exports raw issuer seeds.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import { installCustody, releaseCustody, type CustodyCipher } from "../src/custody.ts";
import { mountSettings } from "../src/screens/settings.ts";
import { install } from "./dom.ts";

class MemoryStorage {
  readonly data = new Map<string, string>();
  getItem(key: string): string | null {
    return this.data.get(key) ?? null;
  }
  setItem(key: string, value: string): void {
    this.data.set(key, value);
  }
  removeItem(key: string): void {
    this.data.delete(key);
  }
  clear(): void {
    this.data.clear();
  }
  key(index: number): string | null {
    return [...this.data.keys()][index] ?? null;
  }
  get length(): number {
    return this.data.size;
  }
}

const cipher: CustodyCipher = {
  async seal(plaintext) {
    return `k:${plaintext}`;
  },
  async open(token) {
    return token.startsWith("k:") ? token.slice(2) : null;
  },
};

function mount() {
  const dom = install();
  const storage = new MemoryStorage();
  installCustody(storage as unknown as Storage, cipher, {
    version: 1,
    slots: { identity: JSON.stringify({ handle: "alice" }) },
  });
  const root = dom.document.createElement("div") as unknown as HTMLElement;
  mountSettings(root);
  return { dom, root };
}

test("Settings offers recovery-kit restore and passphrase change, and no plaintext profile export", () => {
  const { dom, root } = mount();
  try {
    assert.match(root.textContent ?? "", /Restore a recovery kit/);
    assert.match(root.textContent ?? "", /Change passphrase/);
    assert.match(root.textContent ?? "", /Recovery kit file/);
    const labels = [...root.querySelectorAll("button")].map((button) => button.textContent ?? "");
    assert.ok(
      !labels.some((label) => label.toLowerCase() === "export"),
      `no per-profile plaintext export: ${labels.join(", ")}`,
    );
    assert.doesNotMatch(root.textContent ?? "", /drypt-profile/);
  } finally {
    releaseCustody();
    dom.cleanup();
  }
});

test("the restore button arms and explains when no file is chosen", async () => {
  const { dom, root } = mount();
  try {
    const restore = [...root.querySelectorAll("button")].find(
      (button) => button.textContent === "Restore a recovery kit",
    ) as HTMLButtonElement | undefined;
    assert.ok(restore);
    restore.click();
    await dom.flush();
    assert.match(root.textContent ?? "", /Choose a recovery kit file first\./);
  } finally {
    releaseCustody();
    dom.cleanup();
  }
});

test("changing the passphrase reports mismatched new passphrases before touching the vault", async () => {
  const { dom, root } = mount();
  try {
    const fields = [...root.querySelectorAll("input[type=password]")] as HTMLInputElement[];
    const current = fields.find((input) => input.getAttribute("aria-label") === "Current passphrase");
    const next = fields.find((input) => input.getAttribute("aria-label") === "New passphrase");
    const confirm = fields.find((input) => input.getAttribute("aria-label") === "Confirm new passphrase");
    assert.ok(current && next && confirm);
    current.value = "old passphrase here";
    next.value = "new passphrase here";
    confirm.value = "different passphrase";
    const change = [...root.querySelectorAll("button")].find(
      (button) => button.textContent === "Change passphrase",
    ) as HTMLButtonElement | undefined;
    assert.ok(change);
    change.click();
    await dom.flush();
    assert.match(root.textContent ?? "", /The new passphrases do not match\./);
  } finally {
    releaseCustody();
    dom.cleanup();
  }
});
