import { useEffect, useSyncExternalStore } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";

import { TINT } from "@/features/home/backdrops";
import { useSettings } from "@/lib/settings";
import { isTauri } from "@/lib/tauri";

const query = () => window.matchMedia("(prefers-color-scheme: dark)");

function subscribe(onChange: () => void) {
  const mql = query();
  mql.addEventListener("change", onChange);
  return () => mql.removeEventListener("change", onChange);
}

/** Live OS color scheme: updates while the app is open when the user switches theme. */
export function useSystemDark(): boolean {
  return useSyncExternalStore(
    subscribe,
    () => query().matches,
    () => false,
  );
}

export function useEffectiveTheme(): "light" | "dark" {
  const { theme } = useSettings().appearance;
  const systemDark = useSystemDark();
  if (theme === "system") return systemDark ? "dark" : "light";
  return theme;
}

/** Applies theme, accent, text scale and motion preferences to the document. */
export function useApplyAppearance() {
  const { appearance, home } = useSettings();
  const effective = useEffectiveTheme();

  useEffect(() => {
    const root = document.documentElement;
    root.classList.toggle("dark", effective === "dark");
    root.style.colorScheme = effective;
  }, [effective]);

  useEffect(() => {
    // Native title bar and traffic lights follow the chosen theme (null = follow the OS).
    if (!isTauri) return;
    const theme = appearance.theme === "system" ? null : appearance.theme;
    getCurrentWindow()
      .setTheme(theme)
      .catch(() => undefined);
  }, [appearance.theme]);

  useEffect(() => {
    const root = document.documentElement;
    root.style.setProperty("--accent-l", String(appearance.accent.l));
    root.style.setProperty("--accent-c", String(appearance.accent.c));
    root.style.setProperty("--accent-h", String(appearance.accent.h));
    root.style.setProperty("--ui-scale", String(appearance.uiScale));
    root.dataset.reduceMotion = String(appearance.reduceMotion);
    root.dataset.density = appearance.density;
  }, [appearance]);

  const tone = effective === "dark" ? appearance.aiDark : appearance.aiLight;
  const backdrop = home[effective];
  useEffect(() => {
    const root = document.documentElement;
    root.dataset.ai = tone;
    root.dataset.tone = appearance.windowTone;
    // The windows take the color of what is behind them (src/styles/globals.css).
    root.style.setProperty("--tint-h", TINT[backdrop]);
  }, [tone, backdrop, appearance.windowTone]);
}
