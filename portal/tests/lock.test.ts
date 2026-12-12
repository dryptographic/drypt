/**
 * The idle lock: one re-armed timer, a disarm, and the five-minute window.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import { IDLE_MS, createIdleLock, type Timers } from "../src/lock.ts";

function fakeClock(): { timers: Timers; advance: (ms: number) => void; pending: () => number } {
  let now = 0;
  let next = 1;
  const pending = new Map<number, { at: number; run: () => void }>();
  return {
    timers: {
      set: (run, ms) => {
        const id = next++;
        pending.set(id, { at: now + ms, run });
        return id;
      },
      clear: (handle) => {
        pending.delete(handle as number);
      },
    },
    advance: (ms) => {
      now += ms;
      for (const [id, timer] of [...pending]) {
        if (timer.at <= now) {
          pending.delete(id);
          timer.run();
        }
      }
    },
    pending: () => pending.size,
  };
}

test("the idle window is five minutes", () => {
  assert.equal(IDLE_MS, 5 * 60_000);
});

test("idle fires once the window passes", () => {
  const clock = fakeClock();
  let fired = 0;
  const lock = createIdleLock(1_000, () => {
    fired += 1;
  }, clock.timers);
  clock.advance(999);
  assert.equal(fired, 0);
  clock.advance(1);
  assert.equal(fired, 1);
  lock.stop();
});

test("activity re-arms the timer", () => {
  const clock = fakeClock();
  let fired = 0;
  const lock = createIdleLock(1_000, () => {
    fired += 1;
  }, clock.timers);
  clock.advance(800);
  lock.touch();
  clock.advance(800);
  assert.equal(fired, 0);
  clock.advance(200);
  assert.equal(fired, 1);
  lock.stop();
});

test("stop disarms it", () => {
  const clock = fakeClock();
  let fired = 0;
  const lock = createIdleLock(1_000, () => {
    fired += 1;
  }, clock.timers);
  lock.stop();
  clock.advance(5_000);
  assert.equal(fired, 0);
  assert.equal(clock.pending(), 0);
});
