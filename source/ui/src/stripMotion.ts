import type { Motion } from "./playbackClock";
import { sourceSpan } from "./waveform";

// A short compositor continuation of established forward transport. It never
// outlives the source observation or the prepared strip's covered pixels.
export function stripMotion(
  motion: Motion | undefined,
  previous: Motion | undefined,
  width: number,
  span: number,
  playbackRate: number | undefined,
  offset: number,
  padding: number,
  at: number,
) {
  if (
    !motion ||
    !previous ||
    !motion.playing ||
    !previous.playing ||
    motion.direct ||
    previous.direct ||
    motion.cued ||
    previous.cued ||
    motion.loop ||
    previous.loop ||
    motion.rate <= 0 ||
    !Number.isFinite(motion.rate) ||
    motion.rate !== previous.rate ||
    motion.key !== previous.key ||
    !["fine", "beat"].includes(motion.quality ?? "") ||
    !["fine", "beat"].includes(previous.quality ?? "")
  )
    return null;
  const speed = (width * motion.rate) / sourceSpan(span, playbackRate);
  const observed = motion.observedAt ?? motion.receivedAt;
  const duration = Math.min(
    75,
    observed + (motion.maxAgeMs ?? 1000) - at,
    ((padding - offset) * 1000) / speed,
  );
  if (!Number.isFinite(speed) || !(speed > 0 && duration > 5)) return null;
  return { speed, duration };
}
