import type { Wave } from "./model";
const tileSize = 512;
const pixelLimit = 8_000_000;
type Paint = (
  ctx: CanvasRenderingContext2D,
  wave: Wave,
  start: number,
  visible: number,
  width: number,
  height: number,
  emphasis: boolean,
) => void;
type Tile = { image: HTMLCanvasElement; pixels: number };
type State = {
  tiles: Map<string, Tile>;
  pixels: number;
  estimateMs: number;
  pending: { key: string; cancel: () => void } | null;
  stats: {
    bandTilesBuilt: number;
    bandTileWarmups: number;
    bandTileBuildMaxMs: number;
  };
};
const states = new WeakMap<Wave, State>();
function stateFor(wave: Wave) {
  let state = states.get(wave);
  if (!state) {
    state = {
      tiles: new Map(),
      pixels: 0,
      estimateMs: 4,
      pending: null,
      stats: { bandTilesBuilt: 0, bandTileWarmups: 0, bandTileBuildMaxMs: 0 },
    };
    states.set(wave, state);
  }
  return state;
}
export function bandTileStats(wave: Wave) {
  const s = states.get(wave);
  return { ...s?.stats, bandTileCachePixels: s?.pixels ?? 0 };
}
export function cancelBandTileWarmup(wave: Wave) {
  const s = states.get(wave);
  s?.pending?.cancel();
  if (s) s.pending = null;
}
// Four resolution levels per octave keep raster resolution at least as high as
// the requested scale, with less than 19% horizontal oversampling. Tempo stays
// exact in the destination mapping; only the reusable image resolution is
// quantized. A continuous pitch movement no longer rebuilds every visible tile
// for each new tempo observation.
export function drawTileBands(
  ctx: CanvasRenderingContext2D,
  wave: Wave,
  start: number,
  visible: number,
  width: number,
  height: number,
  emphasis: boolean,
  paint: Paint,
): boolean {
  const density = ctx.getTransform().a,
    scale = width / visible;
  const rasterScale = 2 ** (Math.ceil(Math.log2(scale) * 4) / 4);
  const pixelWidth = Math.ceil((tileSize + 1) * rasterScale * density),
    pixelHeight = Math.ceil(height * density);
  if (
    !Number.isFinite(pixelWidth * pixelHeight) ||
    !(density > 0 && scale > 0 && height > 0) ||
    pixelWidth > 8192 ||
    pixelWidth * pixelHeight > pixelLimit
  )
    return false;
  const state = stateFor(wave),
    signature = `${rasterScale}:${density}:${height}:${emphasis}`;
  const keyFor = (tile: number) => `${tile}:${signature}`;
  const build = (tile: number) => {
    const started = performance.now(),
      image = document.createElement("canvas");
    image.width = pixelWidth;
    image.height = pixelHeight;
    const context = image.getContext("2d", { willReadFrequently: true });
    if (!context) return null;
    context.fillStyle = "#000";
    context.fillRect(0, 0, pixelWidth, pixelHeight);
    context.scale(density, density);
    paint(
      context,
      wave,
      tile * tileSize,
      pixelWidth / (rasterScale * density),
      pixelWidth / density,
      height,
      emphasis,
    );
    const elapsed = performance.now() - started;
    state.estimateMs = state.estimateMs * 0.75 + elapsed * 0.25;
    state.stats.bandTilesBuilt++;
    state.stats.bandTileBuildMaxMs = Math.max(
      state.stats.bandTileBuildMaxMs,
      elapsed,
    );
    while (
      state.tiles.size >= 64 ||
      state.pixels + pixelWidth * pixelHeight > pixelLimit
    ) {
      const oldest = state.tiles.keys().next().value;
      if (oldest === undefined) break;
      state.pixels -= state.tiles.get(oldest)!.pixels;
      state.tiles.delete(oldest);
    }
    state.tiles.set(keyFor(tile), { image, pixels: pixelWidth * pixelHeight });
    state.pixels += pixelWidth * pixelHeight;
    return image;
  };
  const first = Math.max(0, Math.floor(start / tileSize));
  const last = Math.min(
    Math.ceil(wave.columns.length / tileSize) - 1,
    Math.floor((start + visible) / tileSize),
  );
  // Build before touching the destination so the vector fallback remains safe
  // when a canvas context cannot be allocated.
  const tiles: { tile: number; image: HTMLCanvasElement }[] = [];
  for (let tile = first; tile <= last; tile++) {
    const image = state.tiles.get(keyFor(tile))?.image ?? build(tile);
    if (!image) return false;
    tiles.push({ tile, image });
  }
  ctx.save();
  ctx.beginPath();
  ctx.rect(0, 0, width, height);
  ctx.clip();
  for (const { tile, image } of tiles)
    ctx.drawImage(
      image,
      0,
      0,
      tileSize * rasterScale * density,
      pixelHeight,
      (tile * tileSize - start) * scale,
      0,
      tileSize * scale,
      height,
    );
  ctx.restore();
  const next = last + 1,
    key = keyFor(next);
  if (state.pending && state.pending.key !== key) cancelBandTileWarmup(wave);
  if (
    next >= 0 &&
    next < Math.ceil(wave.columns.length / tileSize) &&
    !state.tiles.has(key) &&
    !state.pending &&
    typeof requestIdleCallback === "function"
  ) {
    const id = requestIdleCallback((deadline) => {
      if (state.pending?.key !== key) return;
      state.pending = null;
      if (deadline.timeRemaining() < Math.max(3, state.estimateMs + 1)) return;
      try {
        if (!state.tiles.has(key) && build(next)) state.stats.bandTileWarmups++;
      } catch {
        /* Optional preparation; direct rendering retries. */
      }
    });
    state.pending = { key, cancel: () => cancelIdleCallback(id) };
  }
  return true;
}
