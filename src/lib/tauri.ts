/**
 * Bridge to the Rust backend. Inside Tauri it calls the generated commands; in a plain
 * browser (Vite preview, unit tests) it falls back to an in-memory mock so the UI still runs.
 */
import { Channel } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";

import {
  commands,
  type AppInfo,
  type CommandError,
  type InstallProgress_Deserialize,
  type InstallProgress_Serialize,
  type Settings_Serialize,
  type UpdateCheck_Serialize,
  type UpdateInfo_Serialize,
} from "@/lib/bindings";
import { DEFAULT_SETTINGS, normalizeSettings, type AppSettings } from "@/lib/settings-model";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const MOCK_KEY = "flymail.mock.settings";
const MOCK_TOKEN = "flymail.mock.update-token";
const MOCK_UPDATE_INFO: UpdateInfo_Serialize = {
  currentVersion: "0.1.0-browser",
  repository: "Nannu01/flymail",
  tokenSaved: false,
  tokenExpires: null,
};

function mockError(kind: CommandError["kind"]): CommandError {
  return { kind, message: kind };
}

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

  updates: {
    async info(): Promise<UpdateInfo_Serialize> {
      if (isTauri) return commands.updateInfo();
      return { ...MOCK_UPDATE_INFO, tokenSaved: localStorage.getItem(MOCK_TOKEN) !== null };
    },
    async saveToken(token: string): Promise<UpdateInfo_Serialize> {
      if (isTauri) return commands.saveUpdateToken(token);
      if (!/^(github_pat_|ghp_)\w+$/.test(token.trim())) throw mockError("updateBadToken");
      localStorage.setItem(MOCK_TOKEN, "1");
      return { ...MOCK_UPDATE_INFO, tokenSaved: true };
    },
    async removeToken(): Promise<UpdateInfo_Serialize> {
      if (isTauri) return commands.removeUpdateToken();
      localStorage.removeItem(MOCK_TOKEN);
      return { ...MOCK_UPDATE_INFO, tokenSaved: false };
    },
    async check(): Promise<UpdateCheck_Serialize> {
      if (isTauri) return commands.checkForUpdate();
      if (localStorage.getItem(MOCK_TOKEN) === null) throw mockError("updateNoToken");
      return { status: "upToDate", version: MOCK_UPDATE_INFO.currentVersion };
    },
    async install(onProgress: (event: InstallProgress_Serialize) => void): Promise<void> {
      if (!isTauri) throw mockError("updateInvalid");
      const channel = new Channel<InstallProgress_Serialize>();
      channel.onmessage = onProgress;
      // The backend serializes the `_Serialize` shape; the generated parameter type is the
      // (looser) `_Deserialize` one.
      await commands.installUpdate(channel as unknown as Channel<InstallProgress_Deserialize>);
    },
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

/** Opens a web page in the user's browser (the WebView itself never navigates away). */
export function openExternal(url: string): void {
  if (isTauri) void openUrl(url);
  else window.open(url, "_blank", "noopener,noreferrer");
}
