import { test } from "node:test";
import assert from "node:assert/strict";
import {
  chooserBridge,
  probeExitAvailability,
} from "./exitCdjCompanionAvailability";

for (const failure of ["offline", "404", "malformed"]) {
  test(`local host retains Exit CDJCompanion when chooser status is ${failure}`, async () => {
    let notifications = 0;
    const fetcher: typeof fetch = async (url) => {
      if (url === "/api/app") return Response.json({ hostControls: true });
      if (failure === "offline") throw new TypeError("Connection refused");
      if (failure === "malformed") return new Response("Not JSON");
      return new Response("Not found", { status: 404 });
    };
    assert.equal(
      await probeExitAvailability(
        new AbortController().signal,
        () => notifications++,
        fetcher,
      ),
      true,
    );
    assert.equal(notifications, 1);
  });
}
test("legacy chooser capability remains supported", async () => {
  const calls: string[] = [];
  const fetcher: typeof fetch = async (url) => {
    calls.push(String(url));
    return url === `${chooserBridge}/status`
      ? Response.json({ exitAvailable: true })
      : new Response("Not found", { status: 404 });
  };
  assert.equal(
    await probeExitAvailability(
      new AbortController().signal,
      () => {},
      fetcher,
    ),
    true,
  );
  assert.equal(calls.length, 2);
});
test("unsupported installations do not acquire an exit control", async () => {
  const fetcher: typeof fetch = async () =>
    Response.json({ hostControls: false, exitAvailable: false });
  assert.equal(
    await probeExitAvailability(
      new AbortController().signal,
      () => assert.fail("Unavailable control"),
      fetcher,
    ),
    false,
  );
});
