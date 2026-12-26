import test from "node:test";
import assert from "node:assert/strict";
import { drawViewportBands as drawBands } from "./bandGeometry";
import type { Wave } from "./model";

test("viewport fallback reuses the raster in both directions and invalidates on seek, zoom, track and density", () => {
  const oldDocument = globalThis.document;
  const oldPath = globalThis.Path2D;
  let fills = 0;
  let density = 2;
  const copies: unknown[][] = [];
  const context = () => ({
    getTransform: () => ({ a: density }),
    save() {},
    restore() {},
    beginPath() {},
    rect() {},
    clip() {},
    translate() {},
    scale() {},
    fillRect() {},
    fill() {
      fills++;
    },
    drawImage(...args: unknown[]) {
      copies.push(args);
    },
  });
  globalThis.Path2D = class {
    moveTo() {}
    lineTo() {}
    closePath() {}
  } as unknown as typeof Path2D;
  globalThis.document = {
    createElement: () => ({ width: 0, height: 0, getContext: context }),
  } as unknown as Document;
  const wave: Wave = {
    tag: "PWV7",
    normalization: 127,
    samplesPerSecond: 150,
    rawColumns: [],
    columns: Array.from({ length: 10000 }, () => ({
      low: 0.5,
      mid: 0.3,
      high: 0.2,
    })),
  };
  const ctx = context() as unknown as CanvasRenderingContext2D;
  const render = (start: number, visible = 1200, input = wave) =>
    drawBands(ctx, input, start, visible, 1000, 200, true);
  try {
    render(1000);
    const firstFills = fills;
    assert.ok(firstFills > 0);
    render(1050);
    render(950);
    assert.equal(
      fills,
      firstFills,
      "small forward/backward jogs must not refill paths",
    );
    assert.equal(copies[0][0], copies[1][0]);
    assert.equal(copies[0][0], copies[2][0]);
    assert.equal(copies[0][3], 2000, "source crop uses physical pixels");
    assert.equal(copies[0][7], 1000, "destination remains in logical pixels");
    render(5000);
    assert.notEqual(copies.at(-1)![0], copies[0][0]);
    const seekImage = copies.at(-1)![0];
    render(5000, 2400);
    assert.notEqual(copies.at(-1)![0], seekImage);
    const zoomImage = copies.at(-1)![0];
    const replacement = { ...wave };
    render(5000, 2400, replacement);
    assert.notEqual(copies.at(-1)![0], zoomImage);
    const trackImage = copies.at(-1)![0];
    density = 1;
    render(5000, 2400, replacement);
    assert.notEqual(copies.at(-1)![0], trackImage);
    const copyCount = copies.length;
    render(5000, 300);
    assert.equal(copies.length, copyCount, "close zoom keeps the vector path");
    drawBands(ctx, wave, 0, 1200, 10000, 200, true);
    assert.equal(
      copies.length,
      copyCount,
      "oversize surfaces must not allocate rasters",
    );
  } finally {
    globalThis.document = oldDocument;
    globalThis.Path2D = oldPath;
  }
});
