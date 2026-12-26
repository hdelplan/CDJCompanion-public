import "./usbPosition.css";
import { useEffect, useState } from "react";
import {
  identifyUsbCable,
  sameUsbDeck,
  usbSessionMessage,
  type UsbPositionDevice,
  type UsbPositionPlayer,
  type UsbPositionStatus,
} from "./usbPositionModel";
type Wizard = {
  player: UsbPositionPlayer;
  before: UsbPositionDevice[];
  removed?: string;
  ambiguous?: boolean;
  resume?: UsbPositionDevice;
};
export function UsbPosition() {
  const [status, setStatus] = useState<UsbPositionStatus | null>(null);
  const [players, setPlayers] = useState<UsbPositionPlayer[]>([]);
  const [wizard, setWizard] = useState<Wizard | null>(null);
  const [manual, setManual] = useState<Record<string, string>>({});
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let cancelled = false;
    let inFlight = false;
    async function refresh() {
      if (inFlight) return;
      inFlight = true;
      try {
        const [usb, live] = await Promise.all([
          fetch("/api/usb-position"),
          fetch("/api/live"),
        ]);
        if (!usb.ok || !live.ok) return;
        const next: UsbPositionStatus = await usb.json();
        const network = await live.json();
        if (!cancelled) {
          setStatus(next);
          setPlayers(network.decks);
        }
      } catch {
        /* Main view reports host connectivity. */
      } finally {
        inFlight = false;
      }
    }
    void refresh();
    const timer = window.setInterval(refresh, 500);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, []);
  useEffect(() => {
    if (!status || !wizard || wizard.ambiguous) return;
    const next = identifyUsbCable(
      wizard.before,
      status.devices,
      wizard.removed,
    );
    if (next.stage === "ambiguous") setWizard({ ...wizard, ambiguous: true });
    else if (next.port && next.port !== wizard.removed)
      setWizard({ ...wizard, removed: next.port });
  }, [status, wizard]);
  async function command(body: object): Promise<boolean> {
    setBusy(true);
    setError("");
    try {
      const response = await fetch("/api/usb-position", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      if (!response.ok) throw Error(await response.text());
      setStatus(await response.json());
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    } finally {
      setBusy(false);
    }
  }
  if (!status?.supported || (!status.devices.length && !wizard)) return null;
  const cards = [...players];
  for (const mapping of status.mappings)
    if (!cards.some((p) => sameUsbDeck(p, mapping.deck)))
      cards.push({ ...mapping.deck, connection: "disconnected" });
  cards.sort((a, b) => a.number - b.number);
  const identification = wizard
    ? identifyUsbCable(wizard.before, status.devices, wizard.removed)
    : null;
  const identified = status.devices.find(
    (d) => d.port === identification?.port,
  );
  return (
    <section className="settings-panel usb-position">
      <div className="usb-position-heading">
        <h3>USB tracking</h3>
        <div className="usb-position-actions">
          <button
            disabled={busy || !!wizard}
            onClick={() =>
              void command(
                status.automatic ? { stop: true } : { action: "automatic" },
              )
            }
          >
            {status.automatic ? "Pause USB tracking" : "Resume USB tracking"}
          </button>
        </div>
      </div>
      <p>
        Play position and loop boundaries are read automatically from connected
        CDJs. ProDJ Link provides player identity and fallback tracking.
      </p>
      <p>60 Hz target per CDJ. Actual rates depend on USB response times.</p>
      {status.automatic && status.discovery?.message && (
        <p role="status">{status.discovery.message}</p>
      )}
      <div className="usb-position-status" role="status">
        {cards.map((player) => {
          const session = status.sessions.find((s) =>
            sameUsbDeck(s.target, player),
          );
          const message = !status.automatic
            ? "Paused · Link"
            : session?.state === "receiving" &&
                session.ageMs !== null &&
                session.ageMs < 200
              ? `USB RAM${session.achievedHz != null ? ` · ${Math.round(session.achievedHz)} Hz actual` : ""}`
              : session?.state === "waiting-track"
                ? "Waiting for a track"
                : session?.state === "recovering" || session?.error
                  ? "Recovering · Link"
                  : "Matching USB · Link";
          return (
            <span
              key={
                player.configurationIdentity ?? `${player.number}@${player.ip}`
              }
            >
              CDJ {player.number} · {message}
            </span>
          );
        })}
      </div>
      <details className="usb-position-setup">
        <summary>Cable setup and diagnostics</summary>
        <p>
          CDJCompanion matches USB connections automatically. Use the cable
          guide if a player stays on Link.
        </p>
        {cards.length === 0 && (
          <p>Connect the CDJs to ProDJ Link to identify their USB cables.</p>
        )}
        {cards.map((player) => {
          const key =
            player.configurationIdentity ?? `${player.number}@${player.ip}`;
          const mapping = status.mappings.find((m) =>
            sameUsbDeck(m.deck, player),
          );
          const device = status.devices.find(
            (d) => d.port === mapping?.device.port,
          );
          const session = status.sessions.find((s) =>
            sameUsbDeck(s.target, player),
          );
          const connected = player.connection === "connected";
          const manualDevice = status.devices.find(
            (d) => d.port === manual[key],
          );
          return (
            <fieldset key={key}>
              <legend>
                CDJ {player.number}
                {player.master === true
                  ? " · Master"
                  : player.master === false
                    ? " · Non-master"
                    : ""}
              </legend>
              <p>
                {mapping
                  ? device
                    ? mapping.verified
                      ? "USB cable verified and connected."
                      : "USB connection changed. Waiting for automatic player verification."
                    : "USB cable disconnected or changed. CDJCompanion will identify it again after reconnecting."
                  : "Waiting for automatic matching. Distinct moving tracks help CDJCompanion identify the cables; use the guide if needed."}
              </p>
              {session && (
                <p
                  className={session.error ? "usb-session-error" : ""}
                  role="status"
                >
                  {usbSessionMessage(session)}
                </p>
              )}
              <div className="usb-position-actions">
                <button
                  disabled={
                    busy ||
                    !!wizard ||
                    !connected ||
                    status.devices.length === 0
                  }
                  onClick={async () => {
                    if (!(await command({ action: "identify" }))) return;
                    if (
                      session?.active &&
                      !(await command({
                        stop: true,
                        port: session.device.port,
                      }))
                    )
                      return;
                    setWizard({
                      player,
                      before: status.devices,
                      resume: session?.active ? device : undefined,
                    });
                  }}
                >
                  {mapping ? "Identify / change cable" : "Identify USB cable"}
                </button>
              </div>
              <details>
                <summary>Connection details / choose manually</summary>
                <p>
                  {player.name} · {player.ip}
                  {mapping ? ` · USB port ${mapping.device.label}` : ""}
                </p>
                {session && (
                  <p>
                    RAM reads: {session.ramReads ?? 0} · Rejected samples:{" "}
                    {session.ramRejected ?? 0}.{" "}
                    {session.ramError ||
                      session.lastError ||
                      "No recorded USB error."}
                  </p>
                )}
                <label>
                  Known USB connection
                  <select
                    disabled={busy || !!session?.active || !!session?.stopping}
                    value={manual[key] ?? ""}
                    onChange={(e) =>
                      setManual((prev) => ({
                        ...prev,
                        [key]: e.target.value,
                      }))
                    }
                  >
                    <option value="">Select only if you know the cable</option>
                    {status.devices.map((d) => (
                      <option key={d.port} value={d.port}>
                        {d.label} · {d.path}
                      </option>
                    ))}
                  </select>
                </label>
                <button
                  disabled={
                    busy ||
                    !manualDevice ||
                    !connected ||
                    !!session?.active ||
                    !!session?.stopping
                  }
                  onClick={() =>
                    void command({
                      action: "remember",
                      ...manualDevice,
                      number: player.number,
                      ip: player.ip,
                      configurationIdentity: player.configurationIdentity,
                    })
                  }
                >
                  Remember for CDJ {player.number}
                </button>
              </details>
            </fieldset>
          );
        })}
        {wizard && (
          <section
            className="usb-cable-wizard"
            aria-label={`Identify CDJ ${wizard.player.number} USB cable`}
          >
            <h4>Identify CDJ {wizard.player.number}’s USB cable</h4>
            {wizard.ambiguous ? (
              <p>
                More than one USB connection changed. Reconnect both cables to
                their original sockets, cancel, and try again with only this
                CDJ’s cable.
              </p>
            ) : identification?.stage === "unplug" ? (
              <p>
                Unplug only CDJ {wizard.player.number}’s USB control cable from
                the Mac or Raspberry Pi. Keep Ethernet and your library USB
                connected. Leave it unplugged until this page asks you to
                reconnect it.
              </p>
            ) : identification?.stage === "reconnect" ? (
              <p>
                Cable detected. Reconnect CDJ {wizard.player.number} to the same
                USB socket on the Mac or Raspberry Pi.
              </p>
            ) : (
              <p>
                CDJ {wizard.player.number}’s cable is identified and
                reconnected. Remember this assignment?
              </p>
            )}
            <button
              disabled={busy}
              onClick={async () => {
                if (!(await command({ action: "identify-end" }))) return;
                if (
                  wizard.resume &&
                  status.devices.some((d) => d.port === wizard.resume?.port)
                )
                  if (
                    !(await command({
                      ...wizard.resume,
                      number: wizard.player.number,
                      ip: wizard.player.ip,
                      configurationIdentity:
                        wizard.player.configurationIdentity,
                    }))
                  )
                    return;
                setWizard(null);
              }}
            >
              Cancel identification
            </button>
            <button
              disabled={
                busy ||
                !!wizard.ambiguous ||
                identification?.stage !== "ready" ||
                !identified
              }
              onClick={async () => {
                if (
                  await command({
                    action: "remember",
                    ...identified,
                    number: wizard.player.number,
                    ip: wizard.player.ip,
                    configurationIdentity: wizard.player.configurationIdentity,
                  })
                )
                  setWizard(null);
              }}
            >
              Remember CDJ {wizard.player.number} cable
            </button>
          </section>
        )}
      </details>
      {(error || status.mappingError) && (
        <p role="status">{error || status.mappingError}</p>
      )}
    </section>
  );
}
