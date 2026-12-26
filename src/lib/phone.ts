/** The phone around the page: bars of the system, the back gesture, permissions.
 * Android calls `flymailBack` and `flymailSystem` (`MainActivity.kt`). */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";

import { api, isTauri } from "@/lib/tauri";
import { useEffectiveTheme } from "@/lib/theme";

declare global {
  interface Window {
    /** True if there was something to go back from; otherwise the app goes away. */
    flymailBack?: () => boolean;
    flymailSystem?: (what: "insets" | "phone" | "theme", value: unknown) => void;
  }
}

type Back = { current: () => void };
/** What is open, the last one on top. */
const stack: Back[] = [];

/** While `active`, the back gesture does this instead of leaving the app. */
export function useBack(active: boolean, back: () => void) {
  const latest = useRef(back);
  useEffect(() => {
    latest.current = back;
  });
  useEffect(() => {
    if (!active) return;
    stack.push(latest);
    return () => {
      stack.splice(stack.indexOf(latest), 1);
    };
  }, [active]);
}

const OVERLAYS = ["dialog", "alertdialog", "menu", "listbox"]
  .map((role) => `[role="${role}"][data-state="open"]`)
  .join(",");

export function goBack(): boolean {
  if (document.querySelector(OVERLAYS)) {
    // Windows and menus already know what to do with Escape, one at a time.
    (document.activeElement ?? document.body).dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
    );
    return true;
  }
  const top = stack.at(-1);
  top?.current();
  return top !== undefined;
}

export const PHONE_KEY = ["phone"];

export function usePhoneStatus() {
  return useQuery({ queryKey: PHONE_KEY, queryFn: api.phone.status, staleTime: Infinity });
}

function setInsets(insets: readonly number[]) {
  for (const [i, side] of ["top", "right", "bottom", "left"].entries())
    document.documentElement.style.setProperty(`--inset-${side}`, `${insets[i] ?? 0}px`);
}

/** Once, around the whole app. */
export function usePhone() {
  const client = useQueryClient();
  const { data } = usePhoneStatus();
  const insets = data?.insets;
  const theme = useEffectiveTheme();

  useEffect(() => {
    if (insets) setInsets(insets);
  }, [insets]);
  useEffect(() => {
    if (isTauri)
      void api.phone.ask(theme === "dark" ? "darkPage" : "lightPage").catch(() => undefined);
  }, [theme]);
  useEffect(() => {
    window.flymailBack = goBack;
    window.flymailSystem = (what, value) => {
      if (what === "insets") setInsets(value as number[]);
      else if (what === "phone") void client.invalidateQueries({ queryKey: PHONE_KEY });
    };
    return () => {
      delete window.flymailBack;
      delete window.flymailSystem;
    };
  }, [client]);
}
