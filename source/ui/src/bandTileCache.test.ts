import test from "node:test";
import assert from "node:assert/strict";
import {
  drawTileBands,
  bandTileStats,
  cancelBandTileWarmup,
} from "./bandTileCache";
import type { Wave } from "./model";

test("raster tiles share finished images across strips, warm the next tile and stay bounded", () => {
  const oldDocument = globalThis.document,
    oldIdle = globalThis.requestIdleCallback,
    oldCancel = globalThis.cancelIdleCallback;
  const jobs = new Map<number, IdleRequestCallback>();
  let density = 1;
  let serial = 0,
    created = 0,
    software = 0;
  const copies: unknown[][] = [],
    painted: number[] = [];
  const context = () => ({
    getTransform: () => ({ a: density }),
    fillRect() {},
    scale() {},
    save() {},
    restore() {},
    beginPath() {},
    rect() {},
    clip() {},
    drawImage(...args: unknown[]) {
      copies.push(args);
    },
  });
  globalThis.document = {
    createElement: () => {
      created++;
      return {
        width: 0,
        height: 0,
        getContext: (
          _type: string,
          options: { willReadFrequently?: boolean },
        ) => {
          if (options?.willReadFrequently) software++;
          return context();
        },
      };
    },
  } as unknown as Document;
  globalThis.requestIdleCallback = (cb) => {
    jobs.set(++serial, cb);
    return serial;
  };
  globalThis.cancelIdleCallback = (id) => {
    jobs.delete(id);
  };
  const wave = {
    columns: Array.from({ length: 100000 }, () => ({
      low: 0.5,
      mid: 0.3,
      high: 0.2,
    })),
  } as Wave;
  const ctx = context() as unknown as CanvasRenderingContext2D;
  const paint = (
    _ctx: CanvasRenderingContext2D,
    _wave: Wave,
    start: number,
  ) => {
    painted.push(start);
  };
  const render = (start: number, height = 200) =>
    drawTileBands(ctx, wave, start, 1200, 1000, height, true, paint);
  try {
    assert.equal(render(0), true);
    assert.deepEqual(painted, [0, 512, 1024]);
    assert.equal(software, 3);
    assert.equal(
      copies[0][3],
      512 * 2 ** (Math.ceil(Math.log2(1000 / 1200) * 4) / 4),
      "source crop uses the reusable raster resolution",
    );
    assert.ok(
      Math.abs(
        Number(copies[0][5]) + Number(copies[0][7]) - Number(copies[1][5]),
      ) < 1e-9,
      "adjacent tile destinations meet without a gap or scale change",
    );
    const first = copies[0][0];
    assert.equal(render(100), true);
    assert.equal(created, 3);
    const peer = context() as unknown as CanvasRenderingContext2D;
    drawTileBands(peer, wave, 0, 1200, 1000, 200, true, paint);
    assert.equal(created, 3, "alternating strip contexts share raster tiles");
    assert.equal(copies.at(-3)![0], first);
    const pending = [...jobs.values()];
    jobs.clear();
    for (const cb of pending)
      cb({ timeRemaining: () => 100, didTimeout: false });
    assert.equal(bandTileStats(wave).bandTileWarmups, 1);
    assert.equal(painted.at(-1), 1536);
    render(1000);
    assert.equal(painted.at(-1), 2048, "only the newly exposed tile is built");
    assert.equal(created, 5);
    const before = created;
    render(1000, 250);
    assert.ok(created > before, "height changes invalidate tiles");
    const priorDensity = created;
    density = 2;
    render(1000, 250);
    assert.ok(
      created > priorDensity,
      "display density changes invalidate raster tiles",
    );
    assert.equal(
      copies.at(-1)![3],
      512 * 2 ** (Math.ceil(Math.log2(1000 / 1200) * 4) / 4) * 2,
    );
    for (let i = 0; i < 150; i++) render(i * 512, 100);
    assert.ok(bandTileStats(wave).bandTileCachePixels <= 8_000_000);
    assert.ok(jobs.size <= 1);
    cancelBandTileWarmup(wave);
    assert.equal(jobs.size, 0);
    const count = copies.length;
    assert.equal(
      drawTileBands(ctx, wave, 0, 100, 10000, 1000, true, paint),
      false,
      "oversize tile falls back before painting destination",
    );
    assert.equal(copies.length, count);
  } finally {
    cancelBandTileWarmup(wave);
    globalThis.document = oldDocument;
    globalThis.requestIdleCallback = oldIdle;
    globalThis.cancelIdleCallback = oldCancel;
  }
});

test("tempo sweeps reuse resolution levels while preserving exact viewport coordinates", () => {
  const oldDocument = globalThis.document,
    oldIdle = globalThis.requestIdleCallback;
  let builds = 0;
  const copies: number[][] = [],
    scales: number[] = [];
  const ctx = {
    getTransform: () => ({ a: 1 }),
    fillRect() {},
    scale() {},
    save() {},
    restore() {},
    beginPath() {},
    rect() {},
    clip() {},
    drawImage(_image: unknown, ...args: number[]) {
      copies.push(args);
    },
  };
  globalThis.document = {
    createElement: () => ({ width: 0, height: 0, getContext: () => ctx }),
  } as unknown as Document;
  globalThis.requestIdleCallback =
    undefined as unknown as typeof requestIdleCallback;
  const wave = {
    columns: Array.from({ length: 10000 }, () => ({
      low: 0.5,
      mid: 0.3,
      high: 0.2,
    })),
  } as Wave;
  const paint = (
    _ctx: unknown,
    _wave: Wave,
    _start: number,
    visible: number,
    width: number,
  ) => {
    builds++;
    scales.push(width / visible);
  };
  try {
    const start = 50;
    for (let i = 0; i <= 200; i++) {
      const rate = 0.94 + i * 0.0005,
        visible = 1200 * rate;
      copies.length = 0;
      assert.equal(
        drawTileBands(
          ctx as unknown as CanvasRenderingContext2D,
          wave,
          start,
          visible,
          1000,
          200,
          true,
          paint,
        ),
        true,
      );
      const scale = 1000 / visible;
      for (let tile = 0; tile < copies.length; tile++) {
        const [sx, sy, sw, sh, dx, dy, dw, dh] = copies[tile];
        assert.deepEqual([sx, sy, dy, dh], [0, 0, 0, 200]);
        assert.equal(sh, 200);
        assert.ok(Math.abs(dx - (tile * 512 - start) * scale) < 1e-9);
        assert.ok(Math.abs(dw - 512 * scale) < 1e-9);
        const rasterScale = sw / 512;
        assert.ok(rasterScale >= scale - 1e-12);
        assert.ok(rasterScale / scale <= 2 ** 0.25 + 1e-12);
        if (tile)
          assert.ok(
            Math.abs(copies[tile - 1][4] + copies[tile - 1][6] - dx) < 1e-9,
          );
      }
    }
    assert.equal(
      builds,
      6,
      "201 distinct pitch values need only two sets of three raster tiles",
    );
    assert.equal(new Set(scales).size, 2);
    drawTileBands(
      ctx as unknown as CanvasRenderingContext2D,
      wave,
      start,
      1200 * 0.94,
      1000,
      200,
      true,
      paint,
    );
    assert.equal(builds, 6);
    drawTileBands(
      ctx as unknown as CanvasRenderingContext2D,
      wave,
      start,
      1200 * 0.94,
      1000,
      200,
      false,
      paint,
    );
    assert.equal(builds, 9);
    const count = copies.length;
    assert.equal(
      drawTileBands(
        ctx as unknown as CanvasRenderingContext2D,
        wave,
        0,
        Infinity,
        1000,
        200,
        true,
        paint,
      ),
      false,
    );
    assert.equal(copies.length, count);
  } finally {
    globalThis.document = oldDocument;
    globalThis.requestIdleCallback = oldIdle;
  }
});
