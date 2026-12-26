import test from "node:test";
import assert from "node:assert/strict";
import { WaveformStrip, stripOffset } from "./waveformStrip";
import type { CanvasSurface } from "./canvasSurface";
import type { Wave } from "./model";

test("strip displacement preserves source scale at both anchors and tempo rates", () => {
  assert.equal(stripOffset(11, 10, 1000, 8), 125);
  assert.equal(stripOffset(9, 10, 1000, 8, -2), -62.5);
  assert.equal(stripOffset(11, 10, 1000, 8, 0), 125);
});

test("strips reuse paints, adopt prepared content, invalidate scenes and cancel bounded idle work", () => {
  const oldDocument = globalThis.document,
    oldPath = globalThis.Path2D;
  const oldIdle = globalThis.requestIdleCallback,
    oldCancel = globalThis.cancelIdleCallback;
  const jobs = new Map<number, IdleRequestCallback>();
  let serial = 0;
  const children: unknown[] = [];
  const ctx = {
    getTransform: () => ({ a: 1 }),
    save() {},
    restore() {},
    beginPath() {},
    rect() {},
    clip() {},
    translate() {},
    scale() {},
    fillRect() {},
    clearRect() {},
    setTransform() {},
    drawImage() {},
    fill() {},
    moveTo() {},
    lineTo() {},
    closePath() {},
    fillText() {},
  };
  const parent = {
    insertBefore(image: unknown) {
      children.push(image);
    },
  };
  const canvas = () => ({
    width: 0,
    height: 0,
    style: {} as Record<string, string>,
    parentElement: parent,
    getContext: () => ctx,
    setAttribute() {},
    remove() {
      const i = children.indexOf(this);
      if (i >= 0) children.splice(i, 1);
    },
  });
  globalThis.document = { createElement: canvas } as unknown as Document;
  globalThis.Path2D = class {
    moveTo() {}
    lineTo() {}
    closePath() {}
  } as unknown as typeof Path2D;
  globalThis.requestIdleCallback = (job) => {
    jobs.set(++serial, job);
    return serial;
  };
  globalThis.cancelIdleCallback = (id) => {
    jobs.delete(id);
  };
  const surface = {
    canvas: canvas(),
    context: ctx,
    width: 1000,
    height: 200,
    density: 1,
    dirty: false,
  } as unknown as CanvasSurface;
  const wave: Wave = {
    tag: "PWV7",
    normalization: 127,
    rawColumns: [],
    samplesPerSecond: 150,
    columns: Array.from({ length: 10000 }, () => ({
      low: 0.5,
      mid: 0.3,
      high: 0.2,
    })),
  };
  const motion = {
    key: "one",
    position: 10,
    receivedAt: 0,
    playing: true,
    rate: 1,
  };
  const options = {
    anchor: 1 / 3,
    playbackRate: 1,
    cues: [{ time: 11, hot: 1, label: "A", color: "#f00" }],
  };
  const strip = new WaveformStrip(surface);
  const idle = () => {
    const pending = [...jobs.values()];
    jobs.clear();
    for (const job of pending)
      job({ timeRemaining: () => 100, didTimeout: false });
  };
  try {
    strip.render(wave, 10, 8, options, motion);
    assert.equal(strip.stats.stripPaints, 1);
    assert.equal(children.length, 1);
    assert.equal(jobs.size, 2, "one tile warmup and one strip preparation");
    for (let i = 0; i < 30; i++)
      strip.render(
        wave,
        10 + i / 100,
        8,
        { ...options, cues: options.cues.map((c) => ({ ...c })) },
        motion,
      );
    assert.equal(
      strip.stats.stripPaints,
      1,
      "unchanged cue values and scrolling reuse the strip",
    );
    idle();
    assert.equal(strip.stats.stripPrepared, 1);
    strip.render(wave, 10.7, 8, options, motion);
    assert.equal(strip.stats.stripAdopted, 1);
    assert.equal(strip.stats.stripPaints, 2);
    assert.equal(children.length, 1);
    const paints = strip.stats.stripPaints;
    strip.render(wave, 80, 8, options, motion);
    assert.equal(
      strip.stats.stripPaints,
      paints + 1,
      "seek refills immediately",
    );
    const before = strip.stats.stripPaints;
    strip.render(wave, 80, 16, options, motion);
    strip.render(wave, 80, 16, { ...options, anchor: 0.5 }, motion);
    strip.render(
      wave,
      80,
      16,
      { ...options, loop: { start: 79, end: 81, estimated: false } },
      motion,
    );
    strip.render(
      wave,
      80,
      16,
      { ...options, cues: [{ ...options.cues[0], time: 81 }] },
      motion,
    );
    strip.render({ ...wave }, 80, 16, options, { ...motion, key: "two" });
    surface.density = 2;
    strip.render(wave, 80, 16, options, motion);
    assert.equal(
      strip.stats.stripPaints,
      before + 6,
      "zoom,anchor,loop,cue,track and density invalidate",
    );
    assert.ok(
      jobs.size <= 2,
      "at most one tile warmup and one strip preparation",
    );
    strip.dispose();
    assert.equal(jobs.size, 0);
    assert.equal(children.length, 0);
    strip.render(wave, 10, 8, options, { ...motion, direct: true });
    assert.ok(
      jobs.size <= 1,
      "jog may warm geometry but never predicts a strip",
    );
    const prepared = strip.stats.stripPrepared;
    idle();
    assert.equal(strip.stats.stripPrepared, prepared);
    strip.dispose();
    Reflect.deleteProperty(globalThis, "requestIdleCallback");
    strip.render(wave, 10, 8, options, motion);
    assert.equal(
      children.length,
      1,
      "strip reuse works without idle callbacks on older WebKit",
    );
    assert.equal(jobs.size, 0);
    surface.width = 10000;
    strip.render(wave, 10, 8, options, motion);
    assert.equal(
      children.length,
      0,
      "oversize viewport uses bounded direct-draw fallback",
    );
  } finally {
    strip.dispose();
    globalThis.document = oldDocument;
    globalThis.Path2D = oldPath;
    globalThis.requestIdleCallback = oldIdle;
    globalThis.cancelIdleCallback = oldCancel;
  }
});
