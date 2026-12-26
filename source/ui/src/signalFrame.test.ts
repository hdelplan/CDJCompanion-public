import { test } from "node:test";
import assert from "node:assert/strict";
import { sameSignalCues } from "./signalFrame";
test("reconstructed identical live cues do not invalidate a stationary waveform", () => {
  const cues = [{ time: 0.106667, hot: 0, label: "CUE", color: "#ffffff" }];
  assert.equal(
    sameSignalCues(
      cues,
      cues.map((c) => ({ ...c })),
    ),
    true,
  );
  assert.equal(sameSignalCues(undefined, []), true);
  for (const change of [
    { time: 0.2 },
    { hot: 1 },
    { label: "CHANGED" },
    { color: "#ff0000" },
  ])
    assert.equal(sameSignalCues(cues, [{ ...cues[0], ...change }]), false);
  assert.equal(sameSignalCues(cues, []), false);
});
