import assert from "node:assert/strict";
import test from "node:test";

import {
  BEATS,
  crestAmplitude,
  crestRadius,
  fallProgress,
  joinPitch,
  MOTION,
  ROLES,
  rgba,
  span,
  spiralRadius,
} from "../src/droplet-motion.ts";

const TAU = Math.PI * 2;

test("the beats run in order from vapour to seam", () => {
  const values = Object.values(BEATS);
  for (let index = 1; index < values.length; index += 1) {
    assert.ok(values[index] > values[index - 1], `beat ${index} follows the one before it`);
  }
  assert.equal(BEATS.vapour, 0, "the loop opens on air");
  assert.equal(BEATS.impact, 0.458, "the drop touches at 0.458");
  assert.ok(BEATS.seam < 1, "the seam is the last stretch, not the end");
});

test("every curve starts at rest and arrives", () => {
  const curves = Object.entries(MOTION) as Array<[string, (t: number) => number]>;
  for (const [name, curve] of curves) {
    // The breath is an offset in [-1, 1], not a 0 to 1 transition.
    if (name === "breathe") continue;
    assert.ok(Math.abs(curve(0)) < 1e-6, `${name} starts at rest`);
    assert.ok(Math.abs(curve(1) - 1) < 5e-3, `${name} arrives at one`);
    for (let step = 0; step <= 20; step += 1) {
      const value = curve(step / 20);
      assert.ok(Number.isFinite(value) && value >= -1 && value <= 1.07, `${name} stays bounded`);
    }
  }
});

test("the bond snaps once, to 1.06, and settles", () => {
  const samples = Array.from({ length: 400 }, (_, index) => MOTION.close(index / 399));
  const peak = Math.max(...samples);
  assert.ok(peak > 1.055 && peak < 1.065, `the overshoot is 1.06, not ${peak.toFixed(4)}`);
  // One hump past 1.05; the rest is a damped ring that stays inside 1%.
  let humps = 0;
  for (let index = 0; index < samples.length; index += 1) {
    if (samples[index] > 1.05 && (index === 0 || samples[index - 1] <= 1.05)) humps += 1;
  }
  assert.equal(humps, 1, "one overshoot, not a bounce");
  for (const value of samples.slice(-40)) {
    assert.ok(Math.abs(value - 1) < 0.01, `settled to ${value.toFixed(4)}`);
  }
  assert.ok(Math.abs(samples[samples.length - 1] - 1) < 1e-3, "it settles on the bond");
});

test("the fall accelerates and stays within its distance", () => {
  let distance = 0;
  let speed = 0;
  for (let step = 1; step <= 60; step += 1) {
    const at = step / 60;
    const next = fallProgress(at);
    const nextSpeed = MOTION.fallSpeed(at);
    assert.ok(next >= distance, "distance never goes back");
    assert.ok(nextSpeed >= speed, "speed never falls");
    assert.ok(next <= 1, "distance stays within the drop");
    distance = next;
    speed = nextSpeed;
  }
  assert.equal(fallProgress(1), 1, "the drop lands exactly on the waterline");
});

test("rings spread as the root of their age and fade as they go", () => {
  assert.equal(crestRadius(0, 100), 0);
  assert.equal(crestRadius(1.9, 100), 100);
  assert.equal(crestRadius(5, 100), 100, "a ring stops at its target");
  const height = (age: number): number => crestAmplitude(1, 20, crestRadius(age, 100), age, 2.4);
  assert.ok(height(0.2) > height(1.5), "the ring fades as it travels");
  assert.equal(crestAmplitude(1, 20, 0, 0.5, 2.4), 0, "a ring of no radius has no height");
});

test("the spiral's pitch closes the seam exactly", () => {
  assert.equal(joinPitch(12, 0), 0);
  assert.equal(joinPitch(12, 1), 12);
  assert.equal(spiralRadius(40, 12, 0), 40);
  assert.equal(spiralRadius(40, 12, TAU), 52, "one turn lands on the next ring");
});

test("a span is clamped to its stretch of the loop", () => {
  assert.equal(span(0.1, 0.4, 0.6), 0);
  assert.equal(span(0.5, 0.4, 0.6), 0.5);
  assert.equal(span(0.9, 0.4, 0.6), 1);
});

test("roles are rgb triples and rgba clamps its alpha", () => {
  for (const [name, value] of Object.entries(ROLES)) {
    assert.match(value, /^\d{1,3},\d{1,3},\d{1,3}$/, name);
  }
  assert.equal(rgba("air", 0.5), "rgba(169,186,225,0.5)");
  assert.equal(rgba("air", 2), "rgba(169,186,225,1)");
  assert.equal(rgba("air", -1), "rgba(169,186,225,0)");
});
