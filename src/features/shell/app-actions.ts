/** Everything a shortcut or the commander can do. */
import { useQueryClient } from "@tanstack/react-query";
import { useMemo } from "react";

import { newEventAt } from "@/features/calendar/navigate";
import { useCalendar } from "@/features/calendar/store";
import { useCalendarView } from "@/features/calendar/view";
import { startCompose } from "@/features/compose/store";
import { showMessagesOf, useContactsUi, usePeople } from "@/features/contacts/data";
import { useMailActions } from "@/features/mail/actions";
import { useMailAccounts, useFolders } from "@/features/mail/data";
import { listController, readerController } from "@/features/mail/list-controller";
import { useMail } from "@/features/mail/store";
import type { FolderRole } from "@/features/mail/types";
import type { ThreadAction } from "@/lib/bindings";
import { currentSettings, useSettings, useUpdateSettings } from "@/lib/settings";
import type { ShortcutId } from "@/lib/shortcuts";

/** The conversations an action is for: the ticked ones, or the open one. */
export function targetThreads(): number[] {
  const { checked, selectedId } = useMail.getState();
  if (checked.size > 0) return [...checked];
  return selectedId === null ? [] : [selectedId];
}

/** Runs an action by name. False when there is nothing to act on: the key stays free. */
export function useAppActions(): (id: ShortcutId) => boolean {
  const client = useQueryClient();
  const { calendar } = useSettings();
  const { setAppearance } = useUpdateSettings();
  const [view, setView] = useCalendarView();
  const actions = useMailActions();
  const { accounts } = useMailAccounts();
  const folders = useFolders();
  const { people } = usePeople();

  return useMemo(() => {
    const { setDay, startNew } = useCalendar.getState();
    const goTo = (role: FolderRole) => {
      const mail = useMail.getState();
      // In the open account when there is one, otherwise in the unified view.
      const here = folders.find((f) => f.key === mail.folderId)?.accountId ?? null;
      const target =
        folders.find((f) => f.accountId === here && f.role === role) ??
        folders.find((f) => f.accountId === null && f.role === role);
      if (target) mail.setFolder(target.key);
    };
    /** False when there is nothing to act on: the key stays free. */
    const act = (action: ThreadAction) => {
      const ids = targetThreads();
      if (ids.length === 0) return false;
      void actions.run(ids, action);
      return true;
    };
    const pick = (kind: "move" | "label" | "snooze") => {
      const threads = targetThreads();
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
        case "commands":
          mail.setCommander(true);
          return true;
        case "assistant":
          mail.setCommander(true, "", true);
          return true;
        case "search":
          if (mail.section === "contacts") {
            document.querySelector<HTMLInputElement>("[data-contact-search]")?.select();
            return true;
          }
          if (mail.section === "calendar") {
            mail.setCommander(true);
            return true;
          }
          mail.setSection("mail");
          mail.setSearch(mail.search ?? "");
          document.querySelector<HTMLInputElement>("[data-mail-search]")?.select();
          return true;
        case "sectionHome":
          mail.setSection("home");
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
          setAppearance({
            sidebarCollapsed: !currentSettings(client).appearance.sidebarCollapsed,
          });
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
          const all = targetThreads().every((t) => list?.thread(t)?.starred);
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
        case "calNew":
          mail.setSection("calendar");
          startNew(newEventAt(useCalendar.getState().day, calendar));
          return true;
        case "calToday":
          mail.setSection("calendar");
          setDay(new Date());
          return true;
        case "calPrevious":
        case "calNext":
          useCalendar.getState().step(view, id === "calNext" ? 1 : -1);
          return true;
        case "calDay":
        case "calWeek":
        case "calMonth":
        case "calAgenda":
          mail.setSection("calendar");
          setView(
            ({ calDay: "day", calWeek: "week", calMonth: "month", calAgenda: "agenda" } as const)[
              id
            ],
          );
          return true;
        case "contactNew":
          mail.setSection("contacts");
          useContactsUi.getState().edit({ id: null });
          return true;
        case "contactWrite":
        case "contactMessages":
        case "contactEdit": {
          const { selected, edit } = useContactsUi.getState();
          const person = people.find((p) => p.cards.some((c) => c.id === selected));
          if (!person) return false;
          if (id === "contactEdit") {
            edit({ id: person.cards[0]!.id });
            return true;
          }
          const email = person.emails[0]?.value;
          if (!email) return false;
          if (id === "contactWrite") void startCompose({ to: [{ name: person.name, email }] });
          else showMessagesOf(email);
          return true;
        }
        default:
          return false;
      }
    };
    return run;
  }, [actions, accounts, folders, people, calendar, client, setAppearance, view, setView]);
}
