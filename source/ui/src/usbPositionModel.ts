export type UsbPositionDevice = { path: string; port: string; label: string };
export type UsbPositionPlayer = {
  number: number;
  ip: string;
  name: string;
  connection: string;
  configurationIdentity?: string;
  trackKey?: string | null;
  master?: boolean | null;
};
export type UsbDeckIdentity = Pick<
  UsbPositionPlayer,
  "number" | "ip" | "name" | "configurationIdentity"
>;
export type UsbPositionSession = {
  device: UsbPositionDevice;
  target: UsbDeckIdentity;
  binding: UsbDeckIdentity | null;
  active: boolean;
  stopping: boolean;
  state: string;
  error: string | null;
  ageMs: number | null;
  ramReads?: number;
  ramRejected?: number;
  ramError?: string | null;
  /** Most recent version response for this USB worker session. */
  ramFirmware?: string | null;
  /** Selected length in beats, after image-specific decoding by the host. */
  failures?: number;
  pollHz?: number;
  achievedHz?: number | null;
  lastError?: string | null;
  roundTripMs: number | null;
};
export type UsbCableMapping = {
  verified: boolean;
  device: Pick<UsbPositionDevice, "port" | "label">;
  deck: UsbDeckIdentity;
};
export type UsbPositionStatus = {
  pollHz?: number;
  supported: boolean;
  raspberryPi?: boolean;
  devices: UsbPositionDevice[];
  sessions: UsbPositionSession[];
  mappings: UsbCableMapping[];
  mappingError: string | null;
  discovery?: { state: string; message: string; error?: string | null };
  active: boolean;
  automatic: boolean;
};
export function sameUsbDeck(a: UsbDeckIdentity, b: UsbDeckIdentity): boolean {
  return a.configurationIdentity && b.configurationIdentity
    ? a.configurationIdentity === b.configurationIdentity
    : a.number === b.number && a.ip === b.ip;
}
export function usbSessionMessage(session: UsbPositionSession): string {
  if (session.stopping) return "Stopping USB tracking…";
  if (session.state === "recovering")
    return `USB recovering automatically: ${session.error ?? "waiting for the connection"}. Using ProDJ Link until fresh positions return.`;
  if (session.error)
    return `USB waiting for reconnection or identification: ${session.error}. Using ProDJ Link.`;
  if (!session.active) return "USB tracking off. Using ProDJ Link.";
  if (session.state === "waiting-track")
    return "USB enabled. Waiting for a track; no need to enable again after loading.";
  if (session.state === "waiting-network")
    return "USB enabled. Waiting for fresh ProDJ Link identity.";
  if (session.state === "settling")
    return "Track changed. Waiting for fresh USB position; using ProDJ Link.";
  if (session.ageMs === null || session.ageMs >= 200)
    return "USB enabled. Waiting for fresh position; using ProDJ Link.";
  return "USB RAM tracking is active.";
}
export type CableIdentification = {
  stage: "unplug" | "reconnect" | "ready" | "ambiguous";
  port?: string;
};
export function identifyUsbCable(
  before: UsbPositionDevice[],
  current: UsbPositionDevice[],
  removed?: string,
): CableIdentification {
  const missing = before.filter((d) => !current.some((c) => c.port === d.port));
  const unexpected = current.some(
    (d) => !before.some((b) => b.port === d.port),
  );
  if (
    unexpected ||
    missing.length > 1 ||
    (removed && missing.some((d) => d.port !== removed))
  )
    return { stage: "ambiguous" };
  if (removed)
    return {
      stage: current.some((d) => d.port === removed) ? "ready" : "reconnect",
      port: removed,
    };
  if (missing.length === 1)
    return { stage: "reconnect", port: missing[0].port };
  return { stage: "unplug" };
}
export function positionInput(player: {
  positionSource?: string;
  usbPositionMethod?: string;
  usbRam?: {
    enabled: boolean;
    positionMode: string;
    loopsMode: string;
    state: string;
    error?: string | null;
    positionActive: boolean;
    loopState?: string;
    loopActive: boolean;
  };
  usbTracking?: { state: string; error?: string | null };
}): { label: string; title: string; tone: string } {
  const ram = player.usbRam;
  if (ram?.enabled && ram.positionMode === "apply") {
    if (
      ram.positionActive &&
      player.usbPositionMethod === "ram-ms" &&
      ram.loopState === "retrying"
    )
      return {
        label: "USB RAM · LOOP RETRY",
        title:
          "RAM position is active. Loop reads are retrying automatically after a USB error.",
        tone: "waiting",
      };
    if (ram.positionActive && player.usbPositionMethod === "ram-ms")
      return {
        label: ram.loopActive ? "USB RAM · LOOP" : "USB RAM",
        title:
          "Play position is coming from USB RAM. " +
          (ram.loopActive
            ? "Loop boundaries are also coming from RAM."
            : "RAM loop scanning is enabled; an active loop is required to display its boundaries."),
        tone: "usb",
      };
    if (ram.state === "waiting-track")
      return {
        label: "USB RAM · ARMED",
        title: "USB tracking is automatic. Load a track to begin.",
        tone: "waiting",
      };
    if (ram.state === "unsupported")
      return {
        label: "USB · RAM UNAVAILABLE",
        title:
          "This firmware is not supported by the RAM reader. Using the available tracking fallback.",
        tone: "waiting",
      };
    return {
      label: "USB RAM · RETRYING",
      title:
        (ram.error ? ram.error + ". " : "Waiting for fresh RAM data. ") +
        "RAM retries automatically. A temporary fallback may be displayed until fresh RAM readings return.",
      tone: "waiting",
    };
  }
  if (player.positionSource === "usb-bp")
    return {
      label: "USB LIVE",
      title: "Position is coming from this CDJ’s USB connection.",
      tone: "usb",
    };
  const state = player.usbTracking?.state;
  if (state === "recovering")
    return {
      label: "LINK · USB RECOVERING",
      title: `${player.usbTracking?.error ?? "USB connection interrupted"}. CDJCompanion retries automatically and uses ProDJ Link until fresh USB positions return.`,
      tone: "waiting",
    };
  if (state === "error")
    return {
      label: "LINK · USB WAITING",
      title: `${player.usbTracking?.error ?? "USB input interrupted"}. Using ProDJ Link while automatic discovery waits for the USB connection and a verified deck identity.`,
      tone: "error",
    };
  if (state === "waiting-track")
    return {
      label: "USB ARMED",
      title: "USB is enabled and will begin tracking after a track is loaded.",
      tone: "waiting",
    };
  if (state && !["disabled", "stopped", "stopping"].includes(state))
    return {
      label: "LINK · USB WAITING",
      title: "Using ProDJ Link while waiting for a fresh USB observation.",
      tone: "waiting",
    };
  return {
    label: "LINK",
    title: "Position is coming from ProDJ Link.",
    tone: "link",
  };
}

/** Show the input actually supplying a usable position, independently of recovery state. */
export function positionTrafficLight(
  player: Parameters<typeof positionInput>[0] & {
    connection?: string;
    position?: number | null;
    positionQuality?: string;
    positionAgeMs?: number | null;
    statusAgeMs?: number | null;
  },
): { label: string; title: string; tone: "usb" | "link" | "error" } {
  const detail = positionInput(player);
  const available =
    player.connection === "connected" &&
    typeof player.position === "number" &&
    Number.isFinite(player.position) &&
    player.positionQuality !== "unavailable";
  if (
    available &&
    player.positionSource === "usb-bp" &&
    player.positionAgeMs != null &&
    player.positionAgeMs < 200
  ) {
    return { label: "USB tracking active", title: detail.title, tone: "usb" };
  }
  if (
    available &&
    player.positionSource !== "usb-bp" &&
    player.statusAgeMs != null &&
    player.statusAgeMs < 500
  ) {
    return {
      label: "ProDJ Link tracking active",
      title: "Position is coming from ProDJ Link. " + detail.title,
      tone: "link",
    };
  }
  return {
    label: "Tracking unavailable",
    title: "No fresh play position is available. " + detail.title,
    tone: "error",
  };
}
