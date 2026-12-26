import type { Analysis } from "./model";
// The live current cue is reconstructed on telemetry updates. Compare visual
// values so unchanged cue objects do not force a full stationary canvas redraw.
export function sameSignalCues(
  a: Analysis["cues"],
  b: Analysis["cues"],
): boolean {
  if (a === b) return true;
  if ((a?.length ?? 0) !== (b?.length ?? 0)) return false;
  return (a ?? []).every((cue, i) => {
    const other = b![i];
    return (
      cue.time === other.time &&
      cue.hot === other.hot &&
      cue.label === other.label &&
      cue.color === other.color
    );
  });
}
