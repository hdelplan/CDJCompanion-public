import { test } from "node:test";
import assert from "node:assert/strict";
import { createCanvasSurface, measureCanvasSurface } from "./canvasSurface";

test("canvas frames reuse layout until resize invalidation, including display scaling", () => {
  const original = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", {
    value: { devicePixelRatio: 2 },
    configurable: true,
  });
  try {
    let reads = 0;
    let width = 1000;
    let physicalWidth = 900;
    const canvas = {
      width: 300,
      height: 150,
      get clientWidth() {
        reads++;
        return width;
      },
      get clientHeight() {
        reads++;
        return 200;
      },
      getBoundingClientRect() {
        reads++;
        return { width: physicalWidth };
      },
      getContext() {
        return {};
      },
    } as unknown as HTMLCanvasElement;
    const surface = createCanvasSurface(canvas);
    measureCanvasSurface(surface);
    assert.equal(canvas.width, 1800);
    assert.equal(canvas.height, 360);
    const initialReads = reads;
    for (let i = 0; i < 120; i++) measureCanvasSurface(surface);
    assert.equal(
      reads,
      initialReads,
      "steady frames must not force layout reads",
    );
    width = 1200;
    physicalWidth = 1080;
    surface.dirty = true;
    measureCanvasSurface(surface);
    assert.equal(canvas.width, 2160);
    assert.equal(canvas.height, 360);
    assert.ok(reads > initialReads);
  } finally {
    if (original) Object.defineProperty(globalThis, "window", original);
    else Reflect.deleteProperty(globalThis, "window");
  }
});
