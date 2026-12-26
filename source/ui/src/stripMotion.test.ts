import test from "node:test";
import assert from "node:assert/strict";
import { stripMotion } from "./stripMotion";
import type { Motion } from "./playbackClock";
const sample: Motion = {
  key: "a",
  source: "usb-bp",
  playing: true,
  rate: 1,
  position: 10,
  receivedAt: 100,
  observedAt: 90,
  maxAgeMs: 200,
  quality: "fine",
};
const plan = (motion = sample, previous = sample, offset = 0, at = 100) =>
  stripMotion(motion, previous, 1000, 8, 1, offset, 126, at);
test("compositor continuation is bounded by observation freshness and strip coverage", () => {
  assert.deepEqual(plan(), { speed: 125, duration: 75 });
  assert.deepEqual(plan(sample, sample, 0, 270), { speed: 125, duration: 20 });
  assert.equal(plan(sample, sample, 0, 290), null);
  assert.deepEqual(plan(sample, sample, 124), { speed: 125, duration: 16 });
  assert.equal(plan(sample, sample, 126), null);
});
test("compositor continuation stops for transport discontinuities and coarse positions", () => {
  for (const extra of [
    { playing: false },
    { direct: true },
    { cued: true },
    { rate: -1 },
    { rate: 0 },
    { rate: NaN },
    { key: "b" },
    { quality: "coarse" as const },
    { loop: { start: 1, end: 2 } },
  ])
    assert.equal(plan({ ...sample, ...extra }), null, JSON.stringify(extra));
  assert.equal(stripMotion(sample, undefined, 1000, 8, 1, 0, 126, 100), null);
  assert.equal(plan(sample, { ...sample, playing: false }), null);
  assert.equal(plan(sample, { ...sample, rate: 2 }), null);
});
