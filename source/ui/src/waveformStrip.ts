import { bandTileStats, cancelBandTileWarmup } from "./bandTileCache";
import { stripMotion } from "./stripMotion";
import { measureCanvasSurface, type CanvasSurface } from "./canvasSurface";
import { sameSignalCues } from "./signalFrame";
import {
  draw,
  drawFixedPlayhead,
  sourceSpan,
  type DrawOptions,
} from "./waveform";
import type { Wave } from "./model";
import type { Motion } from "./playbackClock";

type Scene = {
  wave: Wave;
  key?: string;
  width: number;
  height: number;
  density: number;
  span: number;
  options: DrawOptions;
};
type Strip = { image: HTMLCanvasElement; position: number; scene: Scene };
function sameScene(a: Scene, b: Scene) {
  return (
    a.wave === b.wave &&
    a.key === b.key &&
    a.width === b.width &&
    a.height === b.height &&
    a.density === b.density &&
    a.span === b.span &&
    a.options.playbackRate === b.options.playbackRate &&
    a.options.anchor === b.options.anchor &&
    a.options.emphasis === b.options.emphasis &&
    a.options.duration === b.options.duration &&
    a.options.playheadColor === b.options.playheadColor &&
    a.options.beats === b.options.beats &&
    sameSignalCues(a.options.cues, b.options.cues) &&
    a.options.loop?.start === b.options.loop?.start &&
    a.options.loop?.end === b.options.loop?.end
  );
}
// Source seconds to CSS pixels; extended strips keep exactly the viewport scale.
export function stripOffset(
  position: number,
  base: number,
  width: number,
  span: number,
  rate = 1,
) {
  return ((position - base) * width) / sourceSpan(span, rate);
}

// One visible strip and one spare. Fixed playhead stays on the original canvas;
// the opaque waveform/grid/cue/loop layer moves together under its clipping box.
export class WaveformStrip {
  private active: Strip | null = null;
  private next: Strip | null = null;
  private spare: HTMLCanvasElement | null = null;
  private cancelIdle: (() => void) | null = null;
  private lastPrepareMs = 0;
  private previousMotion: Motion | undefined;
  private animation: {
    value: Animation;
    at: number;
    offset: number;
    speed: number;
    end: number;
  } | null = null;
  private stopMotion() {
    this.animation?.value.cancel();
    this.animation = null;
  }

  readonly stats = {
    stripPaints: 0,
    stripPrepared: 0,
    stripAdopted: 0,
    stripPaintMaxMs: 0,
    stripPrepareFailures: 0,
    stripAnimations: 0,
  };
  constructor(private surface: CanvasSurface) {}
  private cancel() {
    this.cancelIdle?.();
    this.cancelIdle = null;
  }
  dispose() {
    this.cancel();
    this.stopMotion();
    this.previousMotion = undefined;
    if (this.active) cancelBandTileWarmup(this.active.scene.wave);
    this.active?.image.remove();
    this.active = this.next = null;
    this.spare = null;
  }
  private paint(
    scene: Scene,
    position: number,
    image: HTMLCanvasElement,
  ): Strip {
    const started = performance.now();
    const padding = 128 / scene.density;
    const width = scene.width + 2 * padding;
    const pixelWidth = Math.ceil(width * scene.density);
    const pixelHeight = Math.ceil(scene.height * scene.density);
    if (image.width !== pixelWidth) image.width = pixelWidth;
    if (image.height !== pixelHeight) image.height = pixelHeight;
    image.className = "waveform-strip";
    image.setAttribute("aria-hidden", "true");
    image.style.width = `${width}px`;
    image.style.height = `${scene.height}px`;
    image.style.left = `${-padding}px`;
    const context = image.getContext("2d", { alpha: false });
    draw(
      image,
      scene.wave,
      position,
      false,
      (scene.span * width) / scene.width,
      {
        ...scene.options,
        anchor:
          (scene.width * (scene.options.anchor ?? 1 / 3) + padding) / width,
        playheadColor: "rgba(0,0,0,0)",
        surface: {
          canvas: image,
          context,
          width,
          height: scene.height,
          density: scene.density,
          dirty: false,
        },
      },
    );
    this.lastPrepareMs = performance.now() - started;
    this.stats.stripPaintMaxMs = Math.max(
      this.stats.stripPaintMaxMs,
      this.lastPrepareMs,
    );
    this.stats.stripPaints++;
    return { image, position, scene };
  }
  private present(strip: Strip) {
    this.stopMotion();
    if (this.active && this.active.scene.wave !== strip.scene.wave)
      cancelBandTileWarmup(this.active.scene.wave);
    this.surface.canvas.parentElement!.insertBefore(
      strip.image,
      this.surface.canvas,
    );
    this.active?.image.remove();
    this.spare = this.active?.image ?? null;
    this.active = strip;
    drawFixedPlayhead(
      this.surface,
      strip.scene.options.anchor ?? 1 / 3,
      strip.scene.options.playheadColor ?? "#eeeeee",
    );
  }
  private prepare(scene: Scene, motion: Motion | undefined) {
    if (
      this.next ||
      this.cancelIdle ||
      !motion?.playing ||
      motion.direct ||
      motion.cued ||
      motion.loop ||
      !Number.isFinite(motion.rate) ||
      motion.rate <= 0
    )
      return;
    const active = this.active!;
    const job = (budget: number) => {
      this.cancelIdle = null;
      if (
        this.active !== active ||
        budget < Math.max(6, this.lastPrepareMs * 1.25 + 1)
      )
        return;
      const image = this.spare ?? document.createElement("canvas");
      this.spare = null;
      const position =
        active.position +
        ((96 / scene.density) *
          sourceSpan(scene.span, scene.options.playbackRate)) /
          scene.width;
      try {
        this.next = this.paint(scene, position, image);
        this.stats.stripPrepared++;
      } catch {
        // Preparation is optional. Keep the visible strip and refill on demand.
        this.spare = image;
        this.stats.stripPrepareFailures++;
      }
    };
    if (typeof requestIdleCallback === "function") {
      const id = requestIdleCallback((deadline) =>
        job(deadline.timeRemaining()),
      );
      this.cancelIdle = () => cancelIdleCallback(id);
    } else {
      // Older WebKit has no idle callback. Keep immediate reuse, defer prewarm.
      // Synchronous edge refill remains the safe fallback on that platform.
    }
  }
  render(
    wave: Wave | null,
    position: number,
    span: number,
    options: DrawOptions,
    motion?: Motion,
    displayAt?: number,
  ) {
    const { width, height, density } = measureCanvasSurface(this.surface);
    if (
      !wave?.columns.length ||
      !(width > 0 && height > 0 && density > 0) ||
      (Math.ceil(width * density) + 256) * Math.ceil(height * density) >
        4_000_000 ||
      width * density + 256 > 8192
    ) {
      this.dispose();
      draw(this.surface.canvas, wave, position, false, span, {
        ...options,
        surface: this.surface,
      });
      return;
    }
    const scene: Scene = {
      wave,
      key: motion?.key,
      width,
      height,
      density,
      span,
      options: { ...options, surface: undefined },
    };
    const padding = 128 / density;
    let offset = this.active
      ? stripOffset(
          position,
          this.active.position,
          width,
          span,
          options.playbackRate,
        )
      : Infinity;
    if (
      !this.active ||
      !sameScene(this.active.scene, scene) ||
      Math.abs(offset) > padding - 2 / density
    ) {
      this.cancel();
      const image =
        this.next?.image ?? this.spare ?? document.createElement("canvas");
      this.next = null;
      this.spare = null;
      this.present(this.paint(scene, position, image));
      offset = 0;
    } else if (this.next && Math.abs(offset) >= 80 / density) {
      const nextOffset = stripOffset(
        position,
        this.next.position,
        width,
        span,
        options.playbackRate,
      );
      if (
        sameScene(this.next.scene, scene) &&
        Math.abs(nextOffset) < padding - 2 / density
      ) {
        const next = this.next;
        this.next = null;
        this.present(next);
        this.stats.stripAdopted++;
        offset = nextOffset;
      }
    }
    const image = this.active!.image;
    const at = displayAt ?? performance.now();
    const continuation = options.loop
      ? null
      : stripMotion(
          motion,
          this.previousMotion,
          width,
          span,
          options.playbackRate,
          offset,
          padding - 2 / density,
          at,
        );
    this.previousMotion = motion;
    const activeAnimation = this.animation;
    // Reuse for at most 40 ms, only while its predicted position matches the
    // authoritative display sample within one physical pixel. No free running
    // clock: every callback checks source state, freshness, rate and coverage.
    const reusable =
      continuation &&
      activeAnimation &&
      at >= activeAnimation.at &&
      at - activeAnimation.at < 40 &&
      at + 5 < activeAnimation.end &&
      activeAnimation.end <= at + continuation.duration + 0.01 &&
      activeAnimation.speed === continuation.speed &&
      Math.abs(
        offset -
          activeAnimation.offset -
          ((at - activeAnimation.at) * activeAnimation.speed) / 1000,
      ) <=
        1 / density;
    if (!reusable) {
      this.stopMotion();
      image.style.transform = `translateX(${-offset}px)`;
      if (
        continuation &&
        typeof image.animate === "function" &&
        displayAt !== undefined
      ) {
        const value = image.animate(
          [
            { transform: `translateX(${-offset}px)` },
            {
              transform: `translateX(${-offset - (continuation.speed * continuation.duration) / 1000}px)`,
            },
          ],
          {
            duration: continuation.duration,
            easing: "linear",
            fill: "forwards",
          },
        );
        // Default DocumentTimeline and RAF share the display timestamp. Align
        // to that instant even when JS entered the callback late.
        value.startTime = displayAt;
        this.animation = {
          value,
          at,
          offset,
          speed: continuation.speed,
          end: at + continuation.duration,
        };
        this.stats.stripAnimations++;
      }
    }
    this.prepare(scene, motion);
    Object.assign(this.stats, bandTileStats(wave));
  }
}
