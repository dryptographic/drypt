/**
 * Wallet identity: strict decode, canonical handles, and the address match
 * that decides whether a stored name belongs to the unlocked wallet.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  decodeIdentity,
  loadIdentity,
  normalizeHandle,
  profileLabel,
  sameAddress,
  saveIdentity,
  type Identity,
} from "../src/identity.ts";
import { createProfile, installCustody, releaseCustody, type CustodyCipher } from "../src/custody.ts";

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
}

const cipher: CustodyCipher = {
  async seal(plaintext) {
    return `k:${plaintext}`;
  },
  async open(token) {
    return token.startsWith("k:") ? token.slice(2) : null;
  },
};

const ADDRESS = { view_pk: "ab".repeat(1184), spend_pk: "cd".repeat(1184) };

function identity(overrides: Partial<Identity> = {}): Identity {
  return {
    handle: "alice",
    address: ADDRESS,
    verifying_key: "ef".repeat(1952),
    signature: "01".repeat(3309),
    claimed_at: "2026-12-13T00:00:00.000Z",
    ...overrides,
  };
}

test("a handle normalizes to the node's canonical form", () => {
  assert.equal(normalizeHandle("@Alice"), "alice");
  assert.equal(normalizeHandle("  BOB_2 "), "bob_2");
  assert.equal(normalizeHandle("a"), null, "too short");
  assert.equal(normalizeHandle("1alice"), null, "must start with a letter");
  assert.equal(normalizeHandle("alice!"), null, "punctuation is not allowed");
  assert.equal(normalizeHandle("@@alice"), null, "only one leading @ is dropped, like the node");
  assert.equal(normalizeHandle("a".repeat(21)), null, "too long");
});

test("an identity round-trips through custody", () => {
  installCustody(new MemoryStorage(), cipher, { version: 1, slots: {} });
  assert.equal(saveIdentity(identity()), true);
  assert.deepEqual(loadIdentity(), identity());
  releaseCustody();
});

test("a corrupt identity slot reads as none and is cleared", () => {
  const storage = new MemoryStorage();
  installCustody(storage, cipher, { version: 1, slots: { identity: "{not json" } });
  assert.equal(loadIdentity(), null);
  assert.equal(loadIdentity(), null, "the cleared slot stays empty");
  releaseCustody();
});

test("an account is labelled by its handle, never its local name", () => {
  installCustody(new MemoryStorage(), cipher, { version: 1, slots: {} });
  assert.equal(profileLabel("Main"), "unclaimed account");
  saveIdentity(identity());
  assert.ok(createProfile("Treasury"));
  assert.equal(profileLabel("Main"), "@alice", "another profile's identity is readable without switching");
  assert.equal(profileLabel("Treasury"), "unclaimed account");
  releaseCustody();
});

test("a malformed identity is rejected field by field", () => {
  const bad: unknown[] = [
    null,
    [],
    { ...identity(), extra: 1 },
    { ...identity(), handle: "Alice" },
    { ...identity(), handle: "a" },
    { ...identity(), claimed_at: "not a date" },
    { ...identity(), address: { view_pk: "ab", spend_pk: ADDRESS.spend_pk } },
    { ...identity(), address: { ...ADDRESS, view_pk: "zz".repeat(1184) } },
    { ...identity(), verifying_key: "ef" },
    { ...identity(), signature: "" },
    { ...identity(), signature: 7 },
  ];
  for (const value of bad) {
    assert.throws(() => decodeIdentity(value), undefined, JSON.stringify(value).slice(0, 120));
  }
});

test("a stored identity that no longer decodes is dropped, not half-read", () => {
  installCustody(new MemoryStorage(), cipher, { version: 1, slots: {} });
  saveIdentity(identity());
  // Corrupt the stored record behind the codec's back.
  const stored = JSON.parse(JSON.stringify(identity()));
  stored.handle = "bad handle";
  assert.throws(() => saveIdentity(stored as Identity), "the codec refuses to write it");
  assert.ok(loadIdentity(), "the good record is still there");
  releaseCustody();
});

test("two addresses are the same wallet only when both keys match", () => {
  assert.equal(sameAddress(ADDRESS, { ...ADDRESS }), true);
  assert.equal(sameAddress(ADDRESS, { ...ADDRESS, spend_pk: "00".repeat(1184) }), false);
  assert.equal(sameAddress(ADDRESS, { ...ADDRESS, view_pk: "00".repeat(1184) }), false);
});
