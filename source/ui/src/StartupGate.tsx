import { StartupScreen } from "./StartupScreen";
import { useEffect, useState, type ReactNode } from "react";
import type { StartupView } from "./startupStatus";
import "./startup.css";

export function StartupGate({ children }: { children: ReactNode }) {
  const [view, setView] = useState<StartupView>({
    kind: "waiting",
    message: "Starting CDJCompanion…",
  });
  const [continueToApp, setContinueToApp] = useState(false);
  useEffect(() => {
    if (continueToApp || view.kind === "ready") return;
    let cancelled = false;
    let timer: number | undefined;
    let request: AbortController | undefined;
    let timeout: number | undefined;
    async function check() {
      request = new AbortController();
      timeout = window.setTimeout(() => request?.abort(), 5000);
      try {
        const response = await fetch("/api/health", {
          signal: request.signal,
          cache: "no-store",
        });
        if (!response.ok || (await response.json()).product !== "CDJCompanion")
          throw new Error("Host unavailable");
        if (!cancelled) setView({ kind: "ready", message: "" });
      } catch {
        if (!cancelled)
          setView({
            kind: "attention",
            message:
              "Could not reach the CDJCompanion host. Check the connection or continue to CDJCompanion.",
          });
      } finally {
        window.clearTimeout(timeout);
        if (!cancelled) timer = window.setTimeout(check, 1000);
      }
    }
    void check();
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
      window.clearTimeout(timeout);
      request?.abort();
    };
  }, [continueToApp, view.kind === "ready"]);

  if (continueToApp || view.kind === "ready") return <>{children}</>;
  return (
    <StartupScreen view={view} onContinue={() => setContinueToApp(true)} />
  );
}
