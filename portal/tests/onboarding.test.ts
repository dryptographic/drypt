/**
 * The first-run tour: five steps, one recorded completion, replayable, and
 * never a trap when storage is blocked.
 * Run with `pnpm -C portal test` (Node's built-in runner).
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  ONBOARDED_KEY,
  PATHS,
  STEPS,
  completeOnboarding,
  needsOnboarding,
  type OnboardingStorage,
} from "../src/onboarding.ts";

class MemoryStorage implements OnboardingStorage {
  readonly data = new Map<string, string>();

  getItem(key: string): string | null {
    return this.data.get(key) ?? null;
  }

  setItem(key: string, value: string): void {
    this.data.set(key, value);
  }
}

test("the tour has five steps ending in the path choice", () => {
  assert.equal(STEPS.length, 5);
  assert.deepEqual(
    STEPS.map((step) => step.id),
    ["what", "notes", "assets", "safety", "path"],
  );
  for (const step of STEPS) {
    assert.ok(step.title.length > 0, `${step.id} has a title`);
    assert.ok(step.lede.length > 0, `${step.id} has a lede`);
  }
});

test("every path names a distinct screen", () => {
  const ids = PATHS.map((path) => path.id);
  assert.deepEqual([...new Set(ids)], ids);
  for (const id of ["wallet", "assets", "home"]) assert.ok(ids.includes(id), id);
});

test("completion is remembered", () => {
  const storage = new MemoryStorage();
  assert.equal(needsOnboarding(storage), true);
  completeOnboarding(storage);
  assert.equal(needsOnboarding(storage), false);
  const saved = JSON.parse(storage.getItem(ONBOARDED_KEY) ?? "null") as {
    version: number;
    completedAt: string;
  };
  assert.equal(saved.version, 1);
  assert.ok(!Number.isNaN(Date.parse(saved.completedAt)));
});

test("blocked storage never traps the user in the tour", () => {
  const blocked: OnboardingStorage = {
    getItem() {
      throw new Error("blocked");
    },
    setItem() {
      throw new Error("blocked");
    },
  };
  assert.doesNotThrow(() => completeOnboarding(blocked));
  // Unreadable storage counts as "not onboarded": the tour simply reopens.
  assert.equal(needsOnboarding(blocked), true);
});
