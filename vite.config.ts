import fs from "node:fs";
import path from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import type { Plugin } from "vite";
import { defineConfig } from "vitest/config";

const host = process.env.TAURI_DEV_HOST;

/**
 * Data files pdf.js loads on demand, under `/pdfjs/`: character maps, the 14 standard fonts,
 * and the JavaScript decoders for scanned pages. No WebAssembly: the CSP does not allow it.
 */
function pdfjsAssets(): Plugin {
  const root = path.resolve(import.meta.dirname, "node_modules/pdfjs-dist");
  const files = ["cmaps", "standard_fonts", "wasm"].flatMap((dir) =>
    fs
      .readdirSync(path.join(root, dir))
      .filter((f) => dir !== "wasm" || /nowasm|LICENSE_(PDFJS_)?(OPENJPEG|JBIG2)/.test(f))
      .map((f) => `${dir}/${f}`),
  );
  return {
    name: "flymail-pdfjs-assets",
    configureServer(server) {
      server.middlewares.use("/pdfjs/", (req, res, next) => {
        const file = files.find((f) => `/${f}` === req.url?.split("?")[0]);
        if (!file) return next();
        if (file.endsWith(".js")) res.setHeader("Content-Type", "text/javascript");
        fs.createReadStream(path.join(root, file)).pipe(res);
      });
    },
    generateBundle() {
      for (const file of files) {
        this.emitFile({
          type: "asset",
          fileName: `pdfjs/${file}`,
          source: fs.readFileSync(path.join(root, file)),
        });
      }
    },
  };
}

// https://v2.tauri.app/start/frontend/vite/
export default defineConfig({
  plugins: [react(), tailwindcss(), pdfjsAssets()],
  resolve: {
    alias: { "@": path.resolve(import.meta.dirname, "./src") },
  },
  // Tauri expects a fixed port and must see Rust errors in the terminal.
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
  build: {
    // WebKit on macOS 11+ and WebView2 (Chromium) on Windows.
    target: process.env.TAURI_ENV_PLATFORM === "windows" ? "chrome110" : "safari15",
    minify: !process.env.TAURI_ENV_DEBUG ? "oxc" : false,
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
    // Assets load from disk, not the network: one larger bundle costs nothing measurable.
    chunkSizeWarningLimit: 1500,
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
    // The contrast test reads the design tokens with `?raw`; other CSS stays stubbed out.
    css: { include: [/globals\.css/] },
  },
});
