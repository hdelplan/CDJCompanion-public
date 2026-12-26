// Capture scheduling separately from Canvas command submission: raster/composite
// work can miss frames even when the synchronous draw call is inexpensive.
let active = false;
let observers: PerformanceObserver[] = [];
let entries: object[] = [];
let liveMessages = 0;
let liveTotalMs = 0;
let liveMaxMs = 0;
export function recordLiveTiming(milliseconds: number) {
  if (!active) return;
  liveMessages++;
  liveTotalMs += milliseconds;
  liveMaxMs = Math.max(liveMaxMs, milliseconds);
}
export function startBrowserTiming() {
  stopBrowserTiming();
  active = true;
  entries = [];
  liveMessages = liveTotalMs = liveMaxMs = 0;
  if (typeof PerformanceObserver === "undefined") return;
  for (const type of ["longtask", "long-animation-frame"]) {
    if (!PerformanceObserver.supportedEntryTypes?.includes(type)) continue;
    const observer = new PerformanceObserver((list) => {
      for (const entry of list.getEntries()) {
        if (entries.length >= 300) break;
        // Native serialization includes script duration and forced-layout timing
        // where supported. Older WebKit simply omits these optional observers.
        entries.push(entry.toJSON());
      }
    });
    observer.observe({ type });
    observers.push(observer);
  }
}
export function stopBrowserTiming() {
  active = false;
  for (const observer of observers) observer.disconnect();
  observers = [];
  return {
    entries,
    liveMessages,
    liveMeanMs: liveTotalMs / Math.max(1, liveMessages),
    liveMaxMs,
  };
}
