import { drawTileBands } from "./bandTileCache";
// Envelope caching adapted from P2GR/DJM-Rec-for-Android.
// Native PWV7 heights are already display envelopes; do not sqrt them again.
// MIT attribution: THIRD_PARTY_NOTICES.md. Position comes from CDJ telemetry.
import type { Wave } from "./model";
const tileSize = 512;
const cache = new WeakMap<Wave, Map<string, Path2D[]>>();
export function bandHeight(value: number): number {
  return Number.isFinite(value) ? Math.max(0, Math.min(1, value)) : 0;
}
export function drawVectorBands(
  ctx: CanvasRenderingContext2D,
  wave: Wave,
  start: number,
  visible: number,
  width: number,
  height: number,
  emphasis: boolean,
) {
  let tiles = cache.get(wave);
  if (!tiles) {
    tiles = new Map();
    cache.set(wave, tiles);
  }
  const first = Math.max(0, Math.floor(start / tileSize));
  const last = Math.min(
    Math.ceil(wave.columns.length / tileSize) - 1,
    Math.floor((start + visible) / tileSize),
  );
  const masks = [1, 2, 4, 3, 5, 6, 7];
  const colors = [
    "#0055e1",
    "#ffa600",
    "#ffffff",
    "#b4690a",
    "#d2dcfa",
    "#fff0d7",
    "#f5ebd7",
  ];
  const entries: { index: number; paths: Path2D[] }[] = [];
  for (let tile = first; tile <= last; tile++) {
    const key = `${tile}:${emphasis}`;
    let paths = tiles.get(key);
    if (!paths) {
      paths = masks.map(() => new Path2D());
      const offset = tile * tileSize;
      const count = Math.min(tileSize, wave.columns.length - offset - 1);
      // Reuse envelopes across the seven bands and their mirrored vertices.
      // Avoid allocating filter/map arrays for every point on a cache miss.
      const low = new Float64Array(count + 1);
      const mid = new Float64Array(count + 1);
      const high = new Float64Array(count + 1);
      for (let i = 0; i <= count; i++) {
        const c = wave.columns[offset + i];
        low[i] = bandHeight(c.low * (emphasis ? 1.15 : 1));
        mid[i] = bandHeight(c.mid);
        high[i] = bandHeight(c.high);
      }
      for (let band = 0; band < masks.length; band++) {
        const mask = masks[band];
        const amplitude = (i: number) =>
          Math.min(
            mask & 1 ? low[i] : 1,
            mask & 2 ? mid[i] : 1,
            mask & 4 ? high[i] : 1,
          );
        paths[band].moveTo(0, -amplitude(0));
        for (let i = 1; i <= count; i++) paths[band].lineTo(i, -amplitude(i));
        for (let i = count; i >= 0; i--) paths[band].lineTo(i, amplitude(i));
        paths[band].closePath();
      }
      tiles.set(key, paths);
      // Keep nearby geometry bounded, even over a long track or many seeks.
      if (tiles.size > 32) tiles.delete(tiles.keys().next().value!);
    }
    entries.push({ index: tile, paths });
  }
  ctx.save();
  ctx.beginPath();
  ctx.rect(0, 0, width, height);
  ctx.clip();
  ctx.translate(0, height / 2);
  ctx.scale(width / visible, Math.max(1, height / 2 - 14) * 0.91);
  for (let band = 0; band < masks.length; band++) {
    ctx.fillStyle = colors[band];
    for (const entry of entries) {
      ctx.save();
      ctx.translate(entry.index * tileSize - start, 0);
      ctx.fill(entry.paths[band]);
      ctx.restore();
    }
  }
  ctx.restore();
}

// Paths are cheap to submit but are rasterized again by the browser/GPU on
// every moving frame. Cache a viewport with a pixel gutter at the exact current
// scale; scrolling within it then needs one image copy instead of many fills.
const rasters = new WeakMap<
  CanvasRenderingContext2D,
  {
    wave: Wave;
    scale: number;
    height: number;
    density: number;
    emphasis: boolean;
    origin: number;
    image: HTMLCanvasElement;
  }
>();
const rasterTimings = new WeakMap<
  CanvasRenderingContext2D,
  {
    rasterFills: number;
    rasterFillTotalMs: number;
    rasterFillMaxMs: number;
  }
>();
export function bandRasterTiming(ctx: CanvasRenderingContext2D | null) {
  return ctx ? rasterTimings.get(ctx) : undefined;
}
export function drawViewportBands(
  ctx: CanvasRenderingContext2D,
  wave: Wave,
  start: number,
  visible: number,
  width: number,
  height: number,
  emphasis: boolean,
) {
  if (!(visible > 0 && width > 0 && height > 0)) return;
  // At close zoom the geometry is already small; avoid an unnecessary copy.
  if (visible <= tileSize) {
    drawVectorBands(ctx, wave, start, visible, width, height, emphasis);
    return;
  }
  const density = ctx.getTransform().a;
  const scale = width / visible;
  const gutter = 128;
  const pixelWidth = Math.ceil(width * density) + gutter * 2;
  const pixelHeight = Math.ceil(height * density);
  if (
    !(density > 0) ||
    pixelWidth > 8192 ||
    pixelWidth * pixelHeight > 8_000_000
  ) {
    drawVectorBands(ctx, wave, start, visible, width, height, emphasis);
    return;
  }
  let raster = rasters.get(ctx);
  const same =
    raster &&
    raster.wave === wave &&
    raster.scale === scale &&
    raster.height === height &&
    raster.density === density &&
    raster.emphasis === emphasis;
  let offset = raster ? (start - raster.origin) * scale * density : -1;
  if (!same || offset < 0 || offset + width * density > raster!.image.width) {
    const fillStarted = performance.now();
    const image = document.createElement("canvas");
    image.width = pixelWidth;
    image.height = pixelHeight;
    // Prepare the cached envelope on the CPU. On the Pi, GPU path fills here
    // contend with scrolling/compositing and defer expensive raster flushes.
    // Only this offscreen bitmap uses the software hint; visible canvases keep
    // their normal presentation path.
    const paint = image.getContext("2d", { willReadFrequently: true });
    if (!paint) {
      drawVectorBands(ctx, wave, start, visible, width, height, emphasis);
      return;
    }
    // Align the cached origin to physical pixels, leaving room in both jog
    // directions. Rebuild on seeks, zoom, resize, track or bass-style changes.
    const origin =
      (Math.floor(start * scale * density) - gutter) / (scale * density);
    paint.fillStyle = "#000";
    paint.fillRect(0, 0, pixelWidth, pixelHeight);
    paint.scale(density, density);
    drawVectorBands(
      paint,
      wave,
      origin,
      pixelWidth / (scale * density),
      pixelWidth / density,
      height,
      emphasis,
    );
    raster = { wave, scale, height, density, emphasis, origin, image };
    rasters.set(ctx, raster);
    const elapsed = performance.now() - fillStarted;
    const timing = rasterTimings.get(ctx) ?? {
      rasterFills: 0,
      rasterFillTotalMs: 0,
      rasterFillMaxMs: 0,
    };
    timing.rasterFills++;
    timing.rasterFillTotalMs += elapsed;
    timing.rasterFillMaxMs = Math.max(timing.rasterFillMaxMs, elapsed);
    rasterTimings.set(ctx, timing);
    offset = (start - origin) * scale * density;
  }
  ctx.drawImage(
    raster!.image,
    offset,
    0,
    width * density,
    height * density,
    0,
    0,
    width,
    height,
  );
}

export function drawBands(
  ctx: CanvasRenderingContext2D,
  wave: Wave,
  start: number,
  visible: number,
  width: number,
  height: number,
  emphasis: boolean,
) {
  if (!(visible > 0 && width > 0 && height > 0)) return;
  if (
    !drawTileBands(
      ctx,
      wave,
      start,
      visible,
      width,
      height,
      emphasis,
      drawVectorBands,
    )
  )
    drawViewportBands(ctx, wave, start, visible, width, height, emphasis);
}
