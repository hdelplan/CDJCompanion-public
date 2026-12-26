export type StartupView = {
  kind: "waiting" | "ready" | "attention";
  message: string;
};
