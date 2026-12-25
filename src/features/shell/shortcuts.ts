/** Runs the keyboard shortcuts (docs/UI_SPEC.md §16); the list is in `lib/shortcuts.ts`. */
import { useEffect, useMemo } from "react";

import { useMailAccounts, useFolders } from "@/features/mail/data";
import { useMail, type Section } from "@/features/mail/store";
import { useSettings } from "@/lib/settings";
import { keyOf, SHORTCUTS, shortcutMap, withReplyAll, type ShortcutScope } from "@/lib/shortcuts";

import { useAppActions } from "./app-actions";

const SEQUENCE_MS = 1200;

function isTyping(target: Element | null): boolean {
  const el = target as HTMLElement | null;
  return !!el && (el.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName));
}

/** Keys pressed inside a dialog or menu belong to it (Escape closes it, nothing more). */
function inOverlay(target: Element | null): boolean {
  return !!target?.closest?.(
    '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"]:not([data-thread-list]):not([data-section-list]):not([data-contact-list])',
  );
}

/** Keys that mean something else on a button, a tab or a scrolling message. */
const ONLY_IN_LIST = new Set([
  "enter",
  "tab",
  "shift+tab",
  "arrowdown",
  "arrowup",
  "arrowleft",
  "arrowright",
  "backspace",
  "delete",
]);

function inList(target: Element | null): boolean {
  return !target || target === document.body || target.matches?.("[data-thread-list]");
}

/** Where the shortcuts of a scope are heard. */
const HEARD_IN: Partial<Record<ShortcutScope, Section>> = {
  Lista: "mail",
  Lettura: "mail",
  Calendario: "calendar",
  Contatti: "contacts",
};

export function useGlobalShortcuts() {
  const { shortcuts, compose } = useSettings();
  const run = useAppActions();
  const { accounts } = useMailAccounts();
  const folders = useFolders();
  const map = useMemo(
    () => shortcutMap(withReplyAll(shortcuts.custom, compose.replyAll)),
    [shortcuts.custom, compose.replyAll],
  );

  useEffect(() => {
    let prefix: { key: string; at: number } | null = null;

    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing) return;
      const target = e.target instanceof Element ? e.target : null;
      const pressed = keyOf(e);
      if (pressed === null) return;
      const composing = !!target?.closest("[data-composer]");
      if (!composing && inOverlay(target)) return;
      const typing = composing || isTyping(target);

      // A shortcut of two keys (`g` then `i`).
      if (prefix && !typing && e.timeStamp - prefix.at < SEQUENCE_MS) {
        const ids = map.get(`${prefix.key} ${pressed}`);
        prefix = null;
        if (ids?.some(run)) {
          e.preventDefault();
          return;
        }
      }
      prefix = null;

      // ⌘1…9 opens an account's inbox, ⌘0 the unified one.
      const digit = /^mod\+(\d)$/.exec(pressed)?.[1];
      if (digit && !map.has(pressed)) {
        const account = digit === "0" ? null : accounts[Number(digit) - 1];
        if (account === undefined) return;
        const inbox = folders.find(
          (f) => f.role === "inbox" && f.accountId === (account?.id ?? null),
        );
        if (inbox) {
          e.preventDefault();
          useMail.getState().setFolder(inbox.key);
        }
        return;
      }

      const { section } = useMail.getState();
      const ids = (map.get(pressed) ?? []).filter((id) => {
        const { scope } = SHORTCUTS[id];
        if (scope === "Composizione") return false;
        // While writing only the app-wide ones with a modifier: ⌘A and ⌘Z belong to the text.
        if (typing) return scope === "Globale" && pressed.startsWith("mod+");
        return scope === "Globale" || HEARD_IN[scope] === section;
      });
      if (ids.length > 0) {
        // In the calendar nothing else uses the arrows, whatever was clicked last.
        const free = section === "calendar" && /^arrow(left|right)$/.test(pressed);
        if (ONLY_IN_LIST.has(pressed) && !free && !inList(target)) return;
        if (ids.some(run)) e.preventDefault();
        return;
      }
      if (!typing && [...map.keys()].some((k) => k.startsWith(`${pressed} `))) {
        prefix = { key: pressed, at: e.timeStamp };
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [map, run, accounts, folders]);
}
