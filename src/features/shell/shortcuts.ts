/** Runs the keyboard shortcuts (docs/UI_SPEC.md §16); the list is in `lib/shortcuts.ts`. */
import { useEffect, useMemo } from "react";

import { startCompose } from "@/features/compose/store";
import { useMailActions } from "@/features/mail/actions";
import { useAccounts, useFolders } from "@/features/mail/data";
import { listController, readerController } from "@/features/mail/list-controller";
import { useMail } from "@/features/mail/store";
import type { FolderRole } from "@/features/mail/types";
import type { ThreadAction } from "@/lib/bindings";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import { keyOf, SHORTCUTS, shortcutMap, type ShortcutId } from "@/lib/shortcuts";

const SEQUENCE_MS = 1200;

function isTyping(target: Element | null): boolean {
  const el = target as HTMLElement | null;
  return !!el && (el.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName));
}

/** Keys pressed inside a dialog or menu belong to it (Escape closes it, nothing more). */
function inOverlay(target: Element | null): boolean {
  return !!target?.closest?.(
    '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"]:not([data-thread-list])',
  );
}

/** Keys that mean something else on a button, a tab or a scrolling message. */
const ONLY_IN_LIST = new Set([
  "enter",
  "tab",
  "shift+tab",
  "arrowdown",
  "arrowup",
  "backspace",
  "delete",
]);

function inList(target: Element | null): boolean {
  return !target || target === document.body || target.matches?.("[data-thread-list]");
}

export function useGlobalShortcuts() {
  const { appearance, shortcuts } = useSettings();
  const { setAppearance } = useUpdateSettings();
  const actions = useMailActions();
  const { accounts } = useAccounts();
  const folders = useFolders();
  const map = useMemo(() => shortcutMap(shortcuts.custom), [shortcuts.custom]);

  useEffect(() => {
    let prefix: { key: string; at: number } | null = null;

    const goTo = (role: FolderRole) => {
      const mail = useMail.getState();
      // In the open account when there is one, otherwise in the unified view.
      const here = folders.find((f) => f.key === mail.folderId)?.accountId ?? null;
      const target =
        folders.find((f) => f.accountId === here && f.role === role) ??
        folders.find((f) => f.accountId === null && f.role === role);
      if (target) mail.setFolder(target.key);
    };
    const targets = () => {
      const { checked, selectedId } = useMail.getState();
      if (checked.size > 0) return [...checked];
      return selectedId === null ? [] : [selectedId];
    };
    /** False when there is nothing to act on: the key stays free. */
    const act = (action: ThreadAction) => {
      const ids = targets();
      if (ids.length === 0) return false;
      void actions.run(ids, action);
      return true;
    };
    const pick = (kind: "move" | "label" | "snooze") => {
      const threads = targets();
      if (threads.length === 0) return false;
      useMail.getState().setPicker({ kind, threads });
      return true;
    };

    const run = (id: ShortcutId): boolean => {
      const mail = useMail.getState();
      const list = listController.current;
      switch (id) {
        case "compose": {
          const accountId = folders.find((f) => f.key === mail.folderId)?.accountId ?? null;
          if (accounts.length === 0) return false;
          void startCompose({ accountId });
          return true;
        }
        case "search":
          mail.setSection("mail");
          mail.setSearch(mail.search ?? "");
          document.querySelector<HTMLInputElement>("[data-mail-search]")?.select();
          return true;
        case "sectionMail":
        case "sectionCalendar":
        case "sectionContacts":
          mail.setSection(
            (
              {
                sectionMail: "mail",
                sectionCalendar: "calendar",
                sectionContacts: "contacts",
              } as const
            )[id],
          );
          return true;
        case "goInbox":
          goTo("inbox");
          return true;
        case "goStarred":
          goTo("starred");
          return true;
        case "goDrafts":
          goTo("drafts");
          return true;
        case "goSent":
          goTo("sent");
          return true;
        case "goAll":
          goTo("all");
          return true;
        case "settings":
          mail.setSettingsOpen(true);
          return true;
        case "help":
          mail.setSettingsOpen(true, "shortcuts");
          return true;
        case "sidebar":
          setAppearance({ sidebarCollapsed: !appearance.sidebarCollapsed });
          return true;
        case "undo":
          void actions.undo();
          return true;
        case "next":
          list?.move(1);
          return !!list;
        case "previous":
          list?.move(-1);
          return !!list;
        case "open":
          if (mail.selectedId === null) list?.move(1);
          else document.querySelector<HTMLElement>("[data-reader]")?.focus();
          return true;
        case "check":
          if (mail.selectedId === null || !list) return false;
          mail.toggleChecked(mail.selectedId);
          return true;
        case "checkAll":
          if (!list) return false;
          mail.setChecked(list.ids());
          return true;
        case "archive":
        case "trash":
        case "read":
        case "unread":
          return act({ kind: id });
        case "star": {
          const all = targets().every((t) => list?.thread(t)?.starred);
          return act({ kind: all ? "unstar" : "star" });
        }
        case "move":
        case "label":
        case "snooze":
          return pick(id);
        case "nextSection":
          return list?.moveSection(1) ?? false;
        case "previousSection":
          return list?.moveSection(-1) ?? false;
        case "back":
          if (mail.checked.size > 0) mail.setChecked([], null);
          else if (mail.selectedId !== null) mail.select(null);
          else return false;
          return true;
        case "reply":
        case "replyAll":
        case "forward":
          return readerController.current?.reply(id) ?? false;
        case "nextMessage":
          return readerController.current?.step(1) ?? false;
        case "previousMessage":
          return readerController.current?.step(-1) ?? false;
        default:
          return false;
      }
    };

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

      const inMail = useMail.getState().section === "mail";
      const ids = (map.get(pressed) ?? []).filter((id) => {
        const { scope } = SHORTCUTS[id];
        if (scope === "Composizione") return false;
        // While writing only the app-wide ones with a modifier: ⌘A and ⌘Z belong to the text.
        if (typing) return scope === "Globale" && pressed.startsWith("mod+");
        return scope === "Globale" || inMail;
      });
      if (ids.length > 0) {
        if (ONLY_IN_LIST.has(pressed) && !inList(target)) return;
        if (ids.some(run)) e.preventDefault();
        return;
      }
      if (!typing && [...map.keys()].some((k) => k.startsWith(`${pressed} `))) {
        prefix = { key: pressed, at: e.timeStamp };
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [map, actions, accounts, folders, appearance.sidebarCollapsed, setAppearance]);
}
