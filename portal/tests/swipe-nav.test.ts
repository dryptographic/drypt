import assert from "node:assert/strict";
import test from "node:test";

import { createSwipeNav, type SwipeDirection, type SwipeTarget } from "../src/swipe-nav.ts";

type Fake = SwipeTarget & { emit(type: string, event: unknown): void };

function fakeTarget(): Fake {
  const listeners = new Map<string, Set<(event: Event) => void>>();
  return {
    addEventListener(type, listener) {
      let set = listeners.get(type);
      if (!set) listeners.set(type, (set = new Set()));
      set.add(listener);
    },
    removeEventListener(type, listener) {
      listeners.get(type)?.delete(listener);
    },
    emit(type, event) {
      for (const listener of listeners.get(type) ?? []) listener(event as Event);
    },
  };
}

const wheel = (deltaX: number, deltaY = 0): Event =>
  ({ deltaX, deltaY, target: null }) as unknown as Event;

const touch = (clientX: number, clientY: number): Event =>
  ({ touches: [{ clientX, clientY }], target: null }) as unknown as Event;

test("a wheel gesture commits once it passes the threshold", () => {
  const moves: SwipeDirection[] = [];
  const target = fakeTarget();
  createSwipeNav({ onSwipe: (direction) => moves.push(direction), now: () => 0 }, target);
  target.emit("wheel", wheel(60));
  target.emit("wheel", wheel(60));
  assert.deepEqual(moves, []);
  target.emit("wheel", wheel(30));
  assert.deepEqual(moves, ["back"]);
});

test("the momentum tail cannot fire twice", () => {
  let at = 0;
  const moves: SwipeDirection[] = [];
  const target = fakeTarget();
  createSwipeNav({ onSwipe: (direction) => moves.push(direction), now: () => at }, target);
  target.emit("wheel", wheel(80));
  at = 10;
  target.emit("wheel", wheel(80));
  at = 20;
  target.emit("wheel", wheel(400));
  assert.deepEqual(moves, ["back"]);
  // After the cooldown a fresh gesture works again.
  at = 500;
  target.emit("wheel", wheel(80));
  target.emit("wheel", wheel(80));
  assert.deepEqual(moves, ["back", "back"]);
});

test("a vertical scroll keeps scrolling", () => {
  const moves: SwipeDirection[] = [];
  const target = fakeTarget();
  createSwipeNav({ onSwipe: (direction) => moves.push(direction), now: () => 0 }, target);
  target.emit("wheel", wheel(5, 120));
  target.emit("wheel", wheel(5, 120));
  assert.deepEqual(moves, []);
});

test("a horizontal scroller keeps its gesture", () => {
  const moves: SwipeDirection[] = [];
  const target = fakeTarget();
  createSwipeNav(
    { onSwipe: (direction) => moves.push(direction), now: () => 0, trap: () => true },
    target,
  );
  target.emit("wheel", wheel(200));
  assert.deepEqual(moves, []);
});

test("a reversal starts the other direction from zero", () => {
  const moves: SwipeDirection[] = [];
  const target = fakeTarget();
  createSwipeNav({ onSwipe: (direction) => moves.push(direction), now: () => 0 }, target);
  target.emit("wheel", wheel(120));
  target.emit("wheel", wheel(-120));
  assert.deepEqual(moves, []);
  target.emit("wheel", wheel(-30));
  assert.deepEqual(moves, ["forward"]);
});

test("nowhere to go stays quiet", () => {
  const moves: SwipeDirection[] = [];
  const target = fakeTarget();
  createSwipeNav(
    { onSwipe: (direction) => moves.push(direction), now: () => 0, canSwipe: () => false },
    target,
  );
  target.emit("wheel", wheel(200));
  assert.deepEqual(moves, []);
});

test("an edge drag commits, a drag from the middle does not", () => {
  const moves: SwipeDirection[] = [];
  const target = fakeTarget();
  createSwipeNav(
    { onSwipe: (direction) => moves.push(direction), now: () => 0, viewport: () => 1000 },
    target,
  );
  target.emit("touchstart", touch(990, 40));
  target.emit("touchmove", touch(900, 42));
  target.emit("touchend", { touches: [] });
  assert.deepEqual(moves, ["forward"]);

  target.emit("touchstart", touch(500, 40));
  target.emit("touchmove", touch(400, 42));
  target.emit("touchend", { touches: [] });
  assert.deepEqual(moves, ["forward"]);
});

test("subscribers see the gesture and its clear", () => {
  const seen: Array<number | null> = [];
  const target = fakeTarget();
  const nav = createSwipeNav({ onSwipe: () => {}, now: () => 0 }, target);
  nav.subscribe((progress) => seen.push(progress ? progress.progress : null));
  target.emit("wheel", wheel(70));
  assert.deepEqual(seen, [null, 0.5]);
  nav.stop();
  assert.deepEqual(seen, [null, 0.5, null]);
});
