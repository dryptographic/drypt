/**
 * Which node and token the portal boots with: the shell's per-launch answers
 * win over stored ones; a browser keeps the saved preference.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import { configureNode, type NodeConfigDeps } from "../src/node-config.ts";

type Calls = {
  tokens: string[];
  endpoints: string[];
  stored: string[];
};

function deps(overrides: Partial<NodeConfigDeps> = {}): { calls: Calls; deps: NodeConfigDeps } {
  const calls: Calls = { tokens: [], endpoints: [], stored: [] };
  const base: NodeConfigDeps = {
    launchToken: async () => null,
    shellSettings: async () => null,
    isDesktop: () => false,
    storedToken: async () => {
      calls.stored.push("read");
      return null;
    },
    storeToken: async () => true,
    legacyToken: () => "",
    setAuthToken: (token) => calls.tokens.push(token),
    setEndpoint: (endpoint) => calls.endpoints.push(endpoint),
    ...overrides,
  };
  return { calls, deps: base };
}

test("the desktop launch token beats a stored one", async () => {
  const { calls, deps: d } = deps({
    isDesktop: () => true,
    launchToken: async () => "launch-token",
    storedToken: async () => {
      calls.stored.push("read");
      return "stale-stored-token";
    },
    shellSettings: async () => ({ node_endpoint: "http://127.0.0.1:8790" }),
  });
  const result = await configureNode(d, { nodeEndpoint: "http://127.0.0.1:9999" });
  assert.deepEqual(calls.tokens, ["launch-token"], "only the launch token is applied");
  assert.deepEqual(calls.stored, [], "the keychain is not even asked");
  assert.deepEqual(calls.endpoints, ["http://127.0.0.1:8790"], "the shell endpoint beats the preference");
  assert.equal(result.token, "launch-token");
  assert.equal(result.endpoint, "http://127.0.0.1:8790");
});

test("without a launch token the stored desktop token applies", async () => {
  const { calls, deps: d } = deps({
    isDesktop: () => true,
    storedToken: async () => "stored-token",
  });
  const result = await configureNode(d, { nodeEndpoint: "" });
  assert.deepEqual(calls.tokens, ["stored-token"]);
  assert.equal(result.token, "stored-token");
});

test("a legacy token is migrated to the keychain when no stored one exists", async () => {
  const stored: string[] = [];
  const { calls, deps: d } = deps({
    isDesktop: () => true,
    legacyToken: () => "legacy-token",
    storeToken: async (token) => {
      stored.push(token);
      return true;
    },
  });
  const result = await configureNode(d, { nodeEndpoint: "" });
  assert.deepEqual(stored, ["legacy-token"]);
  assert.deepEqual(calls.tokens, ["legacy-token"]);
  assert.equal(result.token, "legacy-token");
});

test("in a browser the saved preference and legacy token are used", async () => {
  const { calls, deps: d } = deps({
    isDesktop: () => false,
    legacyToken: () => "legacy-token",
  });
  const result = await configureNode(d, { nodeEndpoint: "https://node.example" });
  assert.deepEqual(calls.endpoints, ["https://node.example"]);
  assert.deepEqual(calls.tokens, ["legacy-token"]);
  assert.deepEqual(calls.stored, [], "a browser never touches the keychain");
  assert.equal(result.endpoint, "https://node.example");
  assert.equal(result.token, "legacy-token");
});

test("an empty preference keeps the build default endpoint", async () => {
  const { calls, deps: d } = deps();
  const result = await configureNode(d, { nodeEndpoint: "" });
  assert.deepEqual(calls.endpoints, []);
  assert.equal(result.endpoint, null);
  assert.equal(result.token, null);
});
