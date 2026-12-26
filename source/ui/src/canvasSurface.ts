// Canvas layout reads can force the browser to finish pending React/layout work.
// Refresh only after resize invalidation, then reuse these dimensions per frame.
export function createCanvasSurface(canvas: HTMLCanvasElement) {
  return {
    canvas,
    context: canvas.getContext("2d"),
    width: 0,
    height: 0,
    density: 1,
    dirty: true,
  };
}
export type CanvasSurface = ReturnType<typeof createCanvasSurface>;
export function measureCanvasSurface(surface: CanvasSurface) {
  if (!surface.dirty) return surface;
  const { canvas } = surface;
  surface.width = canvas.clientWidth;
  surface.height = canvas.clientHeight;
  surface.density =
    (window.devicePixelRatio || 1) *
    (surface.width ? canvas.getBoundingClientRect().width / surface.width : 1);
  const pixelWidth = Math.max(0, Math.round(surface.width * surface.density));
  const pixelHeight = Math.max(0, Math.round(surface.height * surface.density));
  if (canvas.width !== pixelWidth) canvas.width = pixelWidth;
  if (canvas.height !== pixelHeight) canvas.height = pixelHeight;
  surface.dirty = false;
  return surface;
}
