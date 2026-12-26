import type { StartupView } from "./startupStatus";

export function StartupScreen({
  view,
  onContinue,
}: {
  view: StartupView;
  onContinue: () => void;
}) {
  return (
    <div className="startup-screen">
      <div className="startup-content">
        <svg className="startup-wave" viewBox="0 0 760 280" aria-hidden="true">
          <path d="M20 135 H115 L158 20 L222 260 L288 75 L348 135 H740" />
        </svg>
        <div className="startup-logo" aria-label="CDJCompanion">
          CDJCompanion
        </div>
        <div className="startup-name">CDJCompanion</div>
        <div
          className={`startup-status${view.kind === "attention" ? " startup-attention" : ""}`}
          role="status"
          aria-live="polite"
        >
          {view.kind === "waiting" && (
            <span className="startup-spinner" aria-hidden="true" />
          )}
          <span>{view.message}</span>
        </div>
        {view.kind === "attention" && (
          <button className="startup-continue" onClick={() => onContinue()}>
            Continue to CDJCompanion
          </button>
        )}
      </div>
    </div>
  );
}
