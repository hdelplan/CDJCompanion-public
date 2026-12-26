import { test } from "node:test";
import assert from "node:assert/strict";
import { bandHeight } from "./bandGeometry";
test("native envelope preserves relative heights without inventing signal", () => {
  assert.equal(bandHeight(0.25), 0.25);
  assert.equal(bandHeight(0), 0);
  assert.equal(bandHeight(NaN), 0);
  assert.equal(bandHeight(4), 1);
});

test("cached tile envelopes preserve all seven band intersections and their mirror", async () => {
  const { drawVectorBands } = await import("./bandGeometry");
  const old = globalThis.Path2D;
  const paths: number[][] = [];
  globalThis.Path2D = class {
    values: number[] = [];
    constructor() {
      paths.push(this.values);
    }
    moveTo(_x: number, y: number) {
      this.values.push(y);
    }
    lineTo(_x: number, y: number) {
      this.values.push(y);
    }
    closePath() {}
  } as unknown as typeof Path2D;
  const columns = [
    { low: 0.9, mid: 0.3, high: 0.6 },
    { low: 0, mid: NaN, high: 2 },
    { low: -0.1, mid: 0.8, high: 0.2 },
  ];
  const ctx = {
    save() {},
    restore() {},
    beginPath() {},
    rect() {},
    clip() {},
    translate() {},
    scale() {},
    fill() {},
  } as unknown as CanvasRenderingContext2D;
  try {
    drawVectorBands(
      ctx,
      { columns } as import("./model").Wave,
      0,
      3,
      100,
      100,
      true,
    );
    [1, 2, 4, 3, 5, 6, 7].forEach((mask, band) => {
      const heights = columns.map((c) =>
        Math.min(
          ...[c.low * 1.15, c.mid, c.high]
            .filter((_, i) => mask & (1 << i))
            .map(bandHeight),
        ),
      );
      assert.deepEqual(paths[band], [
        ...heights.map((x) => -x),
        ...[...heights].reverse(),
      ]);
    });
  } finally {
    globalThis.Path2D = old;
  }
});
