import assert from "node:assert/strict";
import test from "node:test";

import { createNavigation } from "../src/navigation.ts";

test("a link opens at the top and remembers where you were", () => {
  const nav = createNavigation("#/home");
  assert.deepEqual(nav.arrive("#/wallet", 420), { hash: "#/wallet", scroll: null });
  assert.equal(nav.can("back"), true);
  // Back restores the scroll you left the first screen at.
  assert.deepEqual(nav.go("back", 80), { hash: "#/home", scroll: 420 });
  assert.equal(nav.can("forward"), true);
  assert.deepEqual(nav.go("forward", 0), { hash: "#/wallet", scroll: 80 });
});

test("a new destination after going back discards the forward branch", () => {
  const nav = createNavigation("#/home");
  nav.arrive("#/wallet", 10);
  nav.go("back", 20);
  assert.equal(nav.can("forward"), true);
  nav.arrive("#/market", 30);
  assert.equal(nav.can("forward"), false);
});

test("the browser's own back is a back, not a new destination", () => {
  const nav = createNavigation("#/home");
  nav.arrive("#/wallet", 100);
  // The browser button lands on a hash the back stack already holds: the
  // scroll recorded when you left Home comes back with it.
  assert.deepEqual(nav.arrive("#/home", 5), { hash: "#/home", scroll: 100 });
  assert.equal(nav.can("forward"), true);
  assert.deepEqual(nav.go("forward", 0), { hash: "#/wallet", scroll: 5 });
});

test("nothing to go back to is no move at all", () => {
  const nav = createNavigation("#/home");
  assert.equal(nav.go("back", 0), null);
  assert.equal(nav.go("forward", 0), null);
});

test("the stacks are capped, oldest first out", () => {
  const nav = createNavigation("#/home", 2);
  for (const hash of ["#/a", "#/b", "#/c"]) nav.arrive(hash, 0);
  assert.equal(nav.go("back", 0)?.hash, "#/b");
  assert.equal(nav.go("back", 0)?.hash, "#/a");
  assert.equal(nav.go("back", 0), null);
});
