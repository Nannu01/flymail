/**
 * Settings as the UI uses them: the generated `Settings_Serialize` type with numbers made
 * non-nullable (Rust serializes non-finite floats as null, which never happens after validation).
 */
import type { AppearanceSettings_Serialize, OklchColor, Settings_Serialize } from "@/lib/bindings";

export type Accent = { l: number; c: number; h: number };
export type Appearance = Omit<AppearanceSettings_Serialize, "accent" | "uiScale"> & {
  accent: Accent;
  uiScale: number;
};
export type AppSettings = { appearance: Appearance; updates: { autoCheck: boolean } };

export const DEFAULT_ACCENT: Accent = { l: 0.55, c: 0.19, h: 260 };

export const DEFAULT_SETTINGS: AppSettings = {
  appearance: {
    theme: "system",
    accent: DEFAULT_ACCENT,
    density: "comfortable",
    uiScale: 1,
    previewLines: 1,
    showAvatars: true,
    showAttachmentChips: true,
    accountIndicator: "stripe",
    readingPane: "right",
    sidebarCollapsed: false,
    reduceMotion: false,
  },
  updates: { autoCheck: true },
};

function num(value: number | null | undefined, fallback: number): number {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

function accent(value: OklchColor | undefined): Accent {
  return {
    l: num(value?.l, DEFAULT_ACCENT.l),
    c: num(value?.c, DEFAULT_ACCENT.c),
    h: num(value?.h, DEFAULT_ACCENT.h),
  };
}

export function normalizeSettings(s: Partial<Settings_Serialize> | undefined): AppSettings {
  const a = { ...DEFAULT_SETTINGS.appearance, ...(s?.appearance ?? {}) };
  return {
    appearance: {
      ...a,
      accent: accent(s?.appearance?.accent),
      uiScale: num(s?.appearance?.uiScale, 1),
    },
    updates: { ...DEFAULT_SETTINGS.updates, ...(s?.updates ?? {}) },
  };
}
