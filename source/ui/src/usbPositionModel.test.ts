import { test } from "node:test";
import assert from "node:assert/strict";
import {
  identifyUsbCable,
  positionInput,
  positionTrafficLight,
  sameUsbDeck,
  usbSessionMessage,
  type UsbPositionSession,
} from "./usbPositionModel";
const player = (number: number) => ({
  number,
  ip: `192.0.2.${number}`,
  name: "CDJ",
  configurationIdentity: `mac:${number}`,
  connection: "connected",
  trackKey: `track:${number}`,
});
const a = { path: "/dev/bus/usb/001/004", port: "port-a", label: "a" };
const b = { path: "/dev/bus/usb/001/005", port: "port-b", label: "b" };
const session: UsbPositionSession = {
  device: a,
  target: player(1),
  binding: player(1),
  active: true,
  stopping: false,
  state: "receiving",
  error: null,
  ageMs: 20,
  ramReads: 10,
  roundTripMs: 6.05,
};
test("deck identity follows its MAC when network addressing changes", () => {
  assert.equal(
    sameUsbDeck(player(1), { ...player(1), ip: "192.0.2.99" }),
    true,
  );
  assert.equal(
    sameUsbDeck(player(1), {
      ...player(1),
      configurationIdentity: "different",
    }),
    false,
  );
});
test("guided identification detects one unplug and same physical socket after reconnect", () => {
  assert.deepEqual(identifyUsbCable([a, b], [a, b]), { stage: "unplug" });
  assert.deepEqual(identifyUsbCable([a, b], [b]), {
    stage: "reconnect",
    port: "port-a",
  });
  assert.deepEqual(identifyUsbCable([a, b], [b], "port-a"), {
    stage: "reconnect",
    port: "port-a",
  });
  assert.deepEqual(
    identifyUsbCable(
      [a, b],
      [{ ...a, path: "/dev/bus/usb/001/009" }, b],
      "port-a",
    ),
    { stage: "ready", port: "port-a" },
  );
});
test("identification refuses multiple cable changes and a different socket", () => {
  assert.equal(identifyUsbCable([a, b], []).stage, "ambiguous");
  assert.equal(
    identifyUsbCable([a, b], [b, { ...a, port: "different" }], "port-a").stage,
    "ambiguous",
  );
  assert.equal(identifyUsbCable([a, b], [a], "port-a").stage, "ambiguous");
});
test("USB armed, failure and fallback are explicit on the waveform view", () => {
  assert.equal(
    positionInput({
      positionSource: "usb-bp",
      usbTracking: { state: "receiving" },
    }).label,
    "USB LIVE",
  );
  assert.equal(
    positionInput({
      positionSource: "bar-phase",
      usbTracking: { state: "error", error: "Malformed USB BP reply" },
    }).label,
    "LINK · USB WAITING",
  );
  assert.match(
    positionInput({
      usbTracking: { state: "error", error: "Malformed USB BP reply" },
    }).title,
    /Malformed USB BP reply/,
  );
  assert.equal(
    positionInput({ usbTracking: { state: "waiting-track" } }).label,
    "USB ARMED",
  );
  assert.equal(
    positionInput({ usbTracking: { state: "settling" } }).label,
    "LINK · USB WAITING",
  );
  assert.equal(positionInput({}).label, "LINK");
});
test("one failure preserves useful error while the other session is live", () => {
  assert.match(
    usbSessionMessage({
      ...session,
      active: false,
      error: "Malformed USB BP reply",
      state: "error",
    }),
    /ProDJ Link/,
  );
  assert.equal(usbSessionMessage(session), "USB RAM tracking is active.");
  assert.match(
    usbSessionMessage({ ...session, state: "waiting-track", ageMs: null }),
    /no need to enable again/,
  );
  assert.match(
    usbSessionMessage({ ...session, state: "settling", ageMs: null }),
    /Track changed/,
  );
  assert.match(
    usbSessionMessage({ ...session, state: "waiting-network", ageMs: null }),
    /ProDJ Link identity/,
  );
});

test("recovering USB explains automatic retries without requiring operator restart", () => {
  assert.match(
    usbSessionMessage({
      ...session,
      state: "recovering",
      error: "partial reply",
    }),
    /recovering automatically/,
  );
  const input = positionInput({
    positionSource: "bar-phase",
    usbTracking: { state: "recovering", error: "partial reply" },
  });
  assert.equal(input.label, "LINK · USB RECOVERING");
  assert.match(input.title, /retries automatically/);
});

test("waveform USB RAM badge reports actual RAM position, loop and retry state", () => {
  const ram = {
    enabled: true,
    positionMode: "apply",
    loopsMode: "apply",
    state: "active",
    positionActive: true,
    loopActive: false,
  };
  const player = {
    positionSource: "usb-bp",
    usbPositionMethod: "ram-ms",
    usbRam: ram,
  };
  assert.equal(positionInput(player).label, "USB RAM");
  assert.equal(
    positionInput({ ...player, usbRam: { ...ram, loopActive: true } }).label,
    "USB RAM · LOOP",
  );
  assert.equal(
    positionInput({
      ...player,
      usbPositionMethod: "bp",
      usbRam: { ...ram, positionActive: false, state: "retrying" },
    }).label,
    "USB RAM · RETRYING",
  );
  assert.equal(
    positionInput({
      ...player,
      usbRam: { ...ram, positionActive: false, state: "waiting-track" },
    }).label,
    "USB RAM · ARMED",
  );
  assert.equal(
    positionInput({ ...player, usbRam: { ...ram, enabled: false } }).label,
    "USB LIVE",
  );
});

test("loop retry leaves RAM position active and reports partial recovery", () => {
  assert.equal(
    positionInput({
      usbPositionMethod: "ram-ms",
      usbRam: {
        enabled: true,
        positionMode: "apply",
        loopsMode: "apply",
        state: "active",
        positionActive: true,
        loopActive: false,
        loopState: "retrying",
      },
    }).label,
    "USB RAM · LOOP RETRY",
  );
});

test("traffic light follows the active fresh position even during USB recovery", () => {
  const live = {
    connection: "connected",
    position: 1,
    positionQuality: "fine",
    statusAgeMs: 10,
    positionAgeMs: 10,
  };
  assert.equal(
    positionTrafficLight({ ...live, positionSource: "usb-bp" }).tone,
    "usb",
  );
  assert.equal(
    positionTrafficLight({
      ...live,
      positionSource: "status-beat-estimate",
      usbTracking: { state: "error", error: "timeout" },
    }).tone,
    "link",
  );
  assert.equal(
    positionTrafficLight({
      ...live,
      positionSource: "usb-bp",
      positionAgeMs: 201,
    }).tone,
    "error",
  );
  assert.equal(
    positionTrafficLight({
      ...live,
      positionSource: "status-beat-estimate",
      statusAgeMs: 501,
    }).tone,
    "error",
  );
  assert.equal(positionTrafficLight({ ...live, position: null }).tone, "error");
  assert.equal(
    positionTrafficLight({ ...live, connection: "disconnected" }).tone,
    "error",
  );
  assert.equal(
    positionTrafficLight({
      ...live,
      positionSource: "usb-bp",
      usbPositionMethod: "ram-ms",
      usbRam: {
        enabled: true,
        positionMode: "apply",
        loopsMode: "apply",
        state: "receiving",
        positionActive: true,
        loopState: "retrying",
        loopActive: false,
      },
    }).tone,
    "usb",
  );
});
