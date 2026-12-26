import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { StartupScreen } from "./src/StartupScreen";
import { defineConfig } from "vite";
import { readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../../", import.meta.url));

export default defineConfig(({ mode }) => ({
  plugins: [
    {
      name: "cdjc-desktop-startup",
      generateBundle() {
        if (mode === "ipad") return;
        // The native window opens before localhost is ready. No server,
        // external assets or scripts are needed for this first frame.
        const style = readFileSync(
          new URL("./src/startup.css", import.meta.url),
          "utf8",
        );
        const screen = renderToStaticMarkup(
          createElement(StartupScreen, {
            view: { kind: "waiting", message: "Starting CDJCompanion…" },
            onContinue: () => {},
          }),
        );
        this.emitFile({
          type: "asset",
          fileName: "startup.html",
          source: `<!doctype html><html lang="en"><head><meta charset="utf-8"><title>CDJCompanion</title><style>*{box-sizing:border-box}${style}</style></head><body>${screen}</body></html>`,
        });
      },
    },
    {
      name: "cdjc-third-party-notices",
      generateBundle() {
        const paths = [
          "LICENSE",
          "THIRD_PARTY_NOTICES.md",
          ...readdirSync(`${root}/third-party-licenses`).map(
            (name) => `third-party-licenses/${name}`,
          ),
        ];
        for (const path of paths) {
          this.emitFile({
            type: "asset",
            fileName: `licenses/${path}`,
            source: readFileSync(`${root}/${path}`),
          });
        }
      },
    },
  ],
  define: {
    __OLC_EXPERIMENTS__: JSON.stringify(
      mode === "ipad" || mode === "experiments",
    ),
  },
  build: {
    target: "safari16",
    outDir:
      mode === "ipad"
        ? "dist-ipad"
        : mode === "experiments"
          ? "dist-experiments"
          : "dist",
  },
  server: { proxy: { "/api": "http://127.0.0.1:8787" } },
}));
