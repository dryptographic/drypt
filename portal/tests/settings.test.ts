/**
 * Portal preferences: a bearer token is never persisted with them.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  loadSettings,
  saveSettings,
  SETTINGS_KEY,
  takeLegacyNodeToken,
  type SettingsStorage,
} from "../src/settings.ts";

function memory(initial: Record<string, string> = {}): SettingsStorage & {
  entries: Map<string, string>;
} {
  const entries = new Map(Object.entries(initial));
  return {
    entries,
    getItem: (key) => entries.get(key) ?? null,
    setItem: (key, value) => {
      entries.set(key, value);
    },
  };
}

test("a legacy node token is taken out of storage exactly once", () => {
  const storage = memory({
    [SETTINGS_KEY]: JSON.stringify({ idleMinutes: 9, nodeToken: "tok" }),
  });
  assert.equal(takeLegacyNodeToken(storage), "tok");
  assert.equal(takeLegacyNodeToken(storage), "");
  const stored = JSON.parse(storage.entries.get(SETTINGS_KEY) ?? "{}");
  assert.equal(stored.nodeToken, undefined);
  assert.equal(stored.idleMinutes, 9, "the other preferences survive the migration");
});

test("saving preferences never writes a token", () => {
  const storage = memory();
  saveSettings({ idleMinutes: 1 }, storage);
  assert.doesNotMatch(storage.entries.get(SETTINGS_KEY) ?? "", /token/i);
  assert.equal(loadSettings(storage).idleMinutes, 1);
});
