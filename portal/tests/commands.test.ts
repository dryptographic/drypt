/**
 * The command palette's vocabulary: screens plus actions, and what a pick
 * means. Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  paletteItems,
  pickPaletteItem,
  type PaletteAction,
} from "../src/commands.ts";

const SCREENS = [
  { id: "home", label: "Home", group: "Start" },
  { id: "wallet", label: "Wallet", group: "Money" },
];

test("the palette lists every screen and every action", () => {
  const actions: PaletteAction[] = [
    { id: "action:lock", label: "Lock the vault", run: () => null },
    { id: "action:copy-address", label: "Copy my address", run: () => "Address copied." },
  ];
  const items = paletteItems(SCREENS, actions);
  assert.deepEqual(
    items.map((item) => item.id),
    ["screen:home", "screen:wallet", "action:lock", "action:copy-address"],
  );
  assert.equal(items[2].group, "Action");
});

test("picking a screen navigates to its hash and announces nothing", async () => {
  const visited: string[] = [];
  const items = paletteItems(SCREENS, []);
  const pick = items.find((item) => item.id === "screen:wallet");
  assert.ok(pick);
  const announcement = await pickPaletteItem(pick, {
    screens: SCREENS,
    actions: [],
    navigate: (hash) => visited.push(hash),
  });
  assert.equal(announcement, null);
  assert.deepEqual(visited, ["#/wallet"]);
});

test("picking an action runs it and returns its sentence", async () => {
  const ran: string[] = [];
  const actions: PaletteAction[] = [
    {
      id: "action:copy-address",
      label: "Copy my address",
      run: async () => {
        ran.push("copy");
        return "Address copied.";
      },
    },
  ];
  const items = paletteItems(SCREENS, actions);
  const pick = items.find((item) => item.id === "action:copy-address");
  assert.ok(pick);
  const announcement = await pickPaletteItem(pick, {
    screens: SCREENS,
    actions,
    navigate: () => {
      throw new Error("an action must not navigate");
    },
  });
  assert.deepEqual(ran, ["copy"]);
  assert.equal(announcement, "Address copied.");
});

test("a failing action reports its error instead of throwing", async () => {
  const actions: PaletteAction[] = [
    {
      id: "action:copy-address",
      label: "Copy my address",
      run: () => {
        throw new Error("The clipboard is not available here.");
      },
    },
  ];
  const announcement = await pickPaletteItem(
    { id: "action:copy-address", label: "Copy my address", group: "Action" },
    { screens: SCREENS, actions, navigate: () => {} },
  );
  assert.equal(announcement, "The clipboard is not available here.");
});

test("an unknown id does nothing", async () => {
  const visited: string[] = [];
  const announcement = await pickPaletteItem(
    { id: "action:nope", label: "Nope", group: "Action" },
    { screens: SCREENS, actions: [], navigate: (hash) => visited.push(hash) },
  );
  assert.equal(announcement, null);
  assert.deepEqual(visited, []);
});
