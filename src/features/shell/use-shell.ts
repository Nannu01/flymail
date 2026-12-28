/** What the app does behind either of its shells, on a computer and on a phone. */
import { useCallback, useEffect } from "react";

import { useAccounts, useMailEvents } from "@/features/mail/data";
import { useMail } from "@/features/mail/store";
import { api } from "@/lib/tauri";
import { useAutoUpdateCheck, useWhatsNew } from "@/lib/updates";

export function useShell() {
  useMailEvents();
  useStartSection();
  const setSettingsOpen = useMail((s) => s.setSettingsOpen);
  const openUpdates = useCallback(() => setSettingsOpen(true, "updates"), [setSettingsOpen]);
  useAutoUpdateCheck(openUpdates);
  const { accounts, isLoading } = useAccounts();
  useWhatsNew(openUpdates, isLoading ? undefined : accounts.length > 0);
}

/** Opens on the Home for those who asked for it, unless they are already elsewhere. */
function useStartSection() {
  useEffect(() => {
    void api
      .getSettings()
      .then(({ general }) => {
        const { section, selectedId, setSection } = useMail.getState();
        if (general.start === "home" && section === "mail" && selectedId === null)
          setSection("home");
      })
      .catch(() => undefined);
  }, []);
}
