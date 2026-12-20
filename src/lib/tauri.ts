/**
 * Bridge to the Rust backend. Inside Tauri it calls the generated commands; in a plain
 * browser (Vite preview, unit tests) it falls back to an in-memory mock so the UI still runs.
 */
import { commands, type AppInfo, type Settings_Serialize } from "@/lib/bindings";
import { DEFAULT_SETTINGS, normalizeSettings, type AppSettings } from "@/lib/settings-model";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const MOCK_KEY = "flymail.mock.settings";

export const api = {
  async appInfo(): Promise<AppInfo> {
    if (isTauri) return commands.appInfo();
    return {
      version: "0.1.0-browser",
      platform: "browser",
      database: { status: "ready", cipherVersion: "mock", schemaVersion: 1 },
    };
  },

  async getSettings(): Promise<AppSettings> {
    if (isTauri) return normalizeSettings(await commands.getSettings());
    const raw = localStorage.getItem(MOCK_KEY);
    return raw ? normalizeSettings(JSON.parse(raw) as Settings_Serialize) : DEFAULT_SETTINGS;
  },

  async saveSettings(settings: AppSettings): Promise<AppSettings> {
    if (isTauri) return normalizeSettings(await commands.saveSettings(settings));
    localStorage.setItem(MOCK_KEY, JSON.stringify(settings));
    return settings;
  },

  async frontendReady(): Promise<void> {
    if (isTauri) await commands.frontendReady(isEvalBlocked());
  },
};

/**
 * True when the CSP stops dynamic code evaluation. The smoke test fails if it does not,
 * proving in the real WebView that `script-src` has no `unsafe-eval` (docs/ROADMAP.md, phase 1).
 */
export function isEvalBlocked(): boolean {
  try {
    // eslint-disable-next-line no-new-func -- deliberate probe: this must throw under our CSP
    new Function("return 1")();
    return false;
  } catch {
    return true;
  }
}
