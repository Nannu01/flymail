import { useEffect } from "react";

import { useMail } from "@/features/mail/store";
import { useSettings, useUpdateSettings } from "@/lib/settings";

function isTyping(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  return !!el && (el.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName));
}

/** Keys pressed inside a dialog or menu belong to it (Escape closes it, nothing more). */
function inOverlay(target: EventTarget | null): boolean {
  const el = target as Element | null;
  return !!el?.closest?.('[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"]');
}

/** Global shortcuts available so far (docs/UI_SPEC.md §16). */
export function useGlobalShortcuts() {
  const { appearance } = useSettings();
  const { setAppearance } = useUpdateSettings();

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey;
      const mail = useMail.getState();
      if (mod && e.key === "\\") {
        e.preventDefault();
        setAppearance({ sidebarCollapsed: !appearance.sidebarCollapsed });
      } else if (mod && e.key === ",") {
        e.preventDefault();
        mail.setSettingsOpen(true);
      } else if (
        (mod && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "f") ||
        (!mod && e.key === "/" && !isTyping(e.target))
      ) {
        // The search bar would open behind a dialog.
        if ((e.target as Element | null)?.closest?.('[role="dialog"], [role="alertdialog"]'))
          return;
        e.preventDefault();
        mail.setSection("mail");
        mail.setSearch(mail.search ?? "");
        document.querySelector<HTMLInputElement>("[data-mail-search]")?.select();
      } else if (mod && e.shiftKey && ["1", "2", "3", "!", '"', "£"].includes(e.key)) {
        // Shift changes the key value on some layouts, so match the physical digit.
        const digit = e.code.replace("Digit", "");
        const target = ({ "1": "mail", "2": "calendar", "3": "contacts" } as const)[digit];
        if (target) {
          e.preventDefault();
          mail.setSection(target);
        }
      } else if (
        !mod &&
        e.key === "Escape" &&
        !isTyping(e.target) &&
        !inOverlay(e.target) &&
        mail.selectedId !== null
      ) {
        mail.select(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [appearance.sidebarCollapsed, setAppearance]);
}
