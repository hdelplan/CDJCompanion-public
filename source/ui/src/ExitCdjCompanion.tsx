import {
  chooserBridge as bridge,
  probeExitAvailability,
} from "./exitCdjCompanionAvailability";
import { useEffect, useRef, useState } from "react";

// The chooser bridge is local to the Pi display. Other shared UI clients do
// not expose a button that would exit someone else's kiosk.
export function ExitCdjCompanion() {
  const [available, setAvailable] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (!["127.0.0.1", "localhost"].includes(location.hostname)) return;
    let cancelled = false;
    let attempts = 0;
    let retry: ReturnType<typeof setTimeout>;
    let controller: AbortController;
    const probe = async () => {
      attempts++;
      controller = new AbortController();
      const timeout = setTimeout(() => controller.abort(), 1500);
      const supported = await probeExitAvailability(controller.signal, () => {
        if (!cancelled) setAvailable(true);
      });
      clearTimeout(timeout);
      if (!cancelled && !supported && attempts < 5)
        retry = setTimeout(probe, 2000);
    };
    void probe();
    return () => {
      cancelled = true;
      controller?.abort();
      clearTimeout(retry);
    };
  }, []);
  async function exit() {
    setBusy(true);
    setError("");
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), 5000);
    try {
      const response = await fetch(`${bridge}/exit`, {
        signal: controller.signal,
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ confirmed: true }),
      });
      const result = await response.json().catch(() => ({}));
      if (!response.ok)
        throw new Error(result.error || "Could not exit CDJCompanion.");
    } catch (reason) {
      setError(
        reason instanceof TypeError ||
          (reason instanceof Error && reason.name === "AbortError")
          ? "The app chooser is unavailable. CDJCompanion is still open. Try again."
          : reason instanceof Error
            ? reason.message
            : String(reason),
      );
      setBusy(false);
    } finally {
      clearTimeout(timeout);
    }
  }
  if (!available) return null;
  return (
    <>
      <button
        onClick={() => {
          setError("");
          setBusy(false);
          dialog.current?.showModal();
        }}
      >
        Exit CDJCompanion
      </button>
      <dialog
        ref={dialog}
        className="exit-cdjc-dialog"
        aria-labelledby="exit-cdjc-title"
        onCancel={(event) => {
          if (busy) event.preventDefault();
        }}
      >
        <h2 id="exit-cdjc-title">Exit CDJCompanion?</h2>
        <p>
          Close CDJCompanion and return to the app chooser. Stop playback on
          CDJs using CDJCompanion before exiting.
        </p>
        {error && <p role="alert">{error}</p>}
        <div className="config-heading-actions">
          <button
            autoFocus
            disabled={busy}
            onClick={() => dialog.current?.close()}
          >
            Cancel
          </button>
          <button disabled={busy} onClick={() => void exit()}>
            {busy ? "Exiting…" : "Exit CDJCompanion"}
          </button>
        </div>
      </dialog>
    </>
  );
}
