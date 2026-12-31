/** The commands on offer, the ones for what is on screen first. */
import {
  AlarmClock,
  Archive,
  ArrowLeftRight,
  BookUser,
  CalendarDays,
  CalendarPlus,
  CheckCheck,
  ChevronLeft,
  ChevronRight,
  Contrast,
  FileText,
  Folder,
  FolderInput,
  Forward,
  Inbox,
  Mail,
  MailOpen,
  MessagesSquare,
  Moon,
  OctagonAlert,
  OctagonX,
  PanelLeft,
  Pencil,
  PenLine,
  RefreshCw,
  Reply,
  ReplyAll,
  Search,
  Send,
  Settings,
  Sparkles,
  SquarePen,
  Star,
  Sun,
  SunMoon,
  Tag,
  Trash2,
  Undo2,
  UserPlus,
  House,
  MailPlus,
  Keyboard,
} from "lucide-react";
import { useMemo } from "react";

import { AccountBubble } from "@/components/mail/account-mark";
import { SenderAvatar } from "@/components/mail/sender-avatar";
import { useProfiles, useStopAgents } from "@/features/agents/data";
import { useAi } from "@/features/ai/data";
import { useCalendars, type Occurrence } from "@/features/calendar/data";
import { keyOfEvent, useCalendar } from "@/features/calendar/store";
import { daysOf, whenText } from "@/features/calendar/time";
import { useTemplates } from "@/features/compose/data";
import { startCompose } from "@/features/compose/store";
import { fill, variablesFor } from "@/features/compose/templates";
import { pictureOf } from "@/features/contacts/picture";
import { useContactsUi, usePeople } from "@/features/contacts/data";
import { searchPeople } from "@/features/contacts/people";
import { useMailActions } from "@/features/mail/actions";
import { CATEGORY_INFO, CATEGORY_ORDER } from "@/features/mail/categories";
import { useMailAccounts, useFolders } from "@/features/mail/data";
import { snoozeChoices, snoozeWhen } from "@/features/mail/snooze";
import { useMail } from "@/features/mail/store";
import { SECTIONS as SETTINGS } from "@/features/settings/sections";
import { SETTINGS_INDEX } from "@/features/settings/settings-index";
import { isPhone } from "@/lib/platform";
import { targetThreads, useAppActions } from "@/features/shell/app-actions";
import { useUpdateSettings } from "@/lib/settings";
import { SHORTCUTS, type ShortcutId } from "@/lib/shortcuts";
import { api } from "@/lib/tauri";

import type { CommandGroup, CommandItem } from "./match";

export function useCommands(
  query: string,
  events: Occurrence[],
): { groups: CommandGroup[]; found: CommandGroup[] } {
  const run = useAppActions();
  const actions = useMailActions();
  const section = useMail((s) => s.section);
  const folderId = useMail((s) => s.folderId);
  const { accounts } = useMailAccounts();
  const folders = useFolders();
  const templates = useTemplates();
  const { people } = usePeople();
  const { calendars } = useCalendars();
  const { setAppearance } = useUpdateSettings();
  const stopAgents = useStopAgents();
  const hasAgents = (useProfiles().data ?? []).some((p) => !p.suspended);
  const selectedContact = useContactsUi((s) => s.selected);
  const { shown: withAi } = useAi();

  const groups = useMemo((): CommandGroup[] => {
    /** An action that has a shortcut: same name, same keys. */
    const act = (
      id: ShortcutId,
      icon: CommandItem["icon"],
      extra: Partial<CommandItem> = {},
    ): CommandItem => ({
      id,
      label: SHORTCUTS[id].label,
      icon,
      shortcut: id,
      run: () => void run(id),
      ...extra,
    });
    const threads = section === "mail" ? targetThreads() : [];
    const out: CommandGroup[] = [];
    if (withAi)
      out.push({
        heading: "AI",
        items: [
          act("assistant", Sparkles, {
            label: isPhone ? "Chiedi all'AI" : "Chiedi all'AI, o falle fare qualcosa",
            words: "intelligenza artificiale claude gemini assistente comando domanda",
            magic: true,
            stays: true,
          }),
        ],
      });

    if (threads.length > 0) {
      const one = threads.length === 1;
      out.push({
        heading: one ? "Conversazione" : "Conversazioni selezionate",
        items: [
          ...(useMail.getState().selectedId !== null && one
            ? [act("reply", Reply), act("replyAll", ReplyAll), act("forward", Forward)]
            : []),
          act("trash", Trash2, { words: "elimina cancella" }),
          act("archive", Archive),
          act("snooze", AlarmClock, { words: "promemoria posticipa rimanda" }),
          act("move", FolderInput, { words: "cartella" }),
          act("label", Tag),
          act("star", Star, { words: "stella preferito contrassegna" }),
          act("unread", Mail),
          act("read", MailOpen),
          {
            id: "spam",
            label: "Segnala come spam",
            icon: OctagonAlert,
            words: "indesiderata",
            run: () => void actions.run(threads, { kind: "spam" }),
          },
          ...snoozeChoices().map((c): CommandItem => ({
            id: `snooze:${c.label}`,
            label: `Ricorda: ${c.label.toLowerCase()}`,
            icon: AlarmClock,
            hint: snoozeWhen(c.at.getTime()),
            words: "dopo promemoria posticipa",
            onSearch: true,
            run: () => void actions.snooze(threads, c.at.getTime()),
          })),
          ...CATEGORY_ORDER.map((c): CommandItem => ({
            id: `category:${c}`,
            label: `Sposta in ${CATEGORY_INFO[c].label}`,
            icon: CATEGORY_INFO[c].icon,
            words: "categoria cambia",
            onSearch: true,
            run: () => void actions.categorize(threads, c, "similar"),
          })),
        ],
      });
    }
    if (section === "calendar")
      out.push({
        heading: "Calendario",
        items: [
          act("calNew", CalendarPlus),
          act("calToday", CalendarDays),
          act("calPrevious", ChevronLeft),
          act("calNext", ChevronRight),
          act("calDay", CalendarDays),
          act("calWeek", CalendarDays),
          act("calMonth", CalendarDays),
          act("calAgenda", CalendarDays),
        ],
      });
    if (section === "contacts") {
      const person = people.find((p) => p.cards.some((c) => c.id === selectedContact));
      out.push({
        heading: person?.name ?? "Contatti",
        items: [
          ...(person
            ? [
                act("contactWrite", Mail),
                act("contactMessages", MessagesSquare),
                act("contactEdit", Pencil),
              ]
            : []),
          act("contactNew", UserPlus),
        ],
      });
    }

    const shown = section === "mail" ? folders.find((f) => f.key === folderId) : undefined;
    if (shown && shown.unread > 0)
      out.push({
        heading: shown.name,
        items: [
          {
            id: "readAll",
            label: "Segna tutto come letto",
            icon: CheckCheck,
            hint: `${shown.unread.toLocaleString("it-IT")} da leggere`,
            words: "lette leggi tutte",
            run: () => void actions.readAll(shown, null, shown.unread),
          },
        ],
      });

    const elsewhere = (s: string) => section !== s;
    out.push({
      heading: "Crea",
      items: [
        act("compose", SquarePen, { label: "Scrivi un messaggio", words: "nuova email mail" }),
        ...(elsewhere("calendar") ? [act("calNew", CalendarPlus, { words: "appuntamento" })] : []),
        ...(elsewhere("contacts") ? [act("contactNew", UserPlus, { onSearch: true })] : []),
        ...templates.map((t): CommandItem => ({
          id: `template:${t.id}`,
          label: `Scrivi con «${t.name}»`,
          icon: FileText,
          words: `modello ${t.subject}`,
          onSearch: true,
          run: () => {
            // The recipient is not known yet: their variables stay, to be filled later.
            const vars = variablesFor(undefined, accounts[0]?.displayName ?? null);
            void startCompose({
              patch: {
                ...(t.subject && { subject: fill(t.subject, vars, false) }),
                bodyHtml: fill(t.bodyHtml, vars, true),
                attachments: t.attachments,
              },
            });
            void api.compose.templateUsed(t.id);
          },
        })),
        ...accounts.map((a): CommandItem => ({
          id: `compose:${a.id}`,
          label: `Scrivi da ${a.label}`,
          visual: <AccountBubble account={a} size={20} />,
          words: a.email,
          onSearch: true,
          run: () => void startCompose({ accountId: a.id }),
        })),
      ],
    });

    const mail = useMail.getState();
    out.push({
      heading: "Vai a",
      items: [
        act("sectionHome", House),
        act("goInbox", Inbox, { label: "Posta in arrivo" }),
        ...(elsewhere("calendar") ? [act("sectionCalendar", CalendarDays)] : []),
        ...(elsewhere("contacts") ? [act("sectionContacts", BookUser)] : []),
        act("search", Search, { label: "Cerca nella posta" }),
        act("goStarred", Star, { label: "Speciali", onSearch: true }),
        act("goDrafts", PenLine, { label: "Bozze", onSearch: true }),
        act("goSent", Send, { label: "Inviati", onSearch: true }),
        act("goAll", Archive, { label: "Tutti i messaggi", onSearch: true }),
        ...accounts.flatMap((a, i): CommandItem[] => {
          const inbox = folders.find((f) => f.accountId === a.id && f.role === "inbox");
          return inbox
            ? [
                {
                  id: `account:${a.id}`,
                  label: `Posta in arrivo di ${a.label}`,
                  visual: <AccountBubble account={a} size={20} />,
                  hint: i < 9 ? undefined : a.email,
                  words: a.email,
                  onSearch: true,
                  run: () => mail.setFolder(inbox.key),
                },
              ]
            : [];
        }),
        ...folders
          .filter((f) => f.accountId !== null && f.role !== "inbox")
          .map((f): CommandItem => ({
            id: `folder:${f.key}`,
            label: f.name,
            icon: Folder,
            hint: accounts.find((a) => a.id === f.accountId)?.label,
            words: `cartella etichetta ${accounts.find((a) => a.id === f.accountId)?.label ?? ""}`,
            onSearch: true,
            run: () => mail.setFolder(f.key),
          })),
      ],
    });

    out.push({
      heading: "Flymail",
      items: [
        ...(section === "mail" ? [act("checkAll", CheckCheck), act("undo", Undo2)] : []),
        {
          id: "sync",
          label: "Sincronizza ora",
          icon: RefreshCw,
          words: "aggiorna controlla posta",
          run: () => {
            void api.mail.syncNow();
            void api.calendar.syncNow();
          },
        },
        ...(hasAgents
          ? [
              {
                id: "stop-agents",
                label: "Interrompi tutti gli agenti",
                icon: OctagonX,
                words: "mcp claude ferma emergenza",
                run: stopAgents,
              },
            ]
          : []),
        act("settings", Settings, { words: "preferenze" }),
        ...(isPhone
          ? []
          : [
              act("sidebar", PanelLeft, { label: "Mostra o comprimi la barra laterale" }),
              act("help", Keyboard),
            ]),
        {
          id: "add-account",
          label: "Aggiungi un account",
          icon: MailPlus,
          words: "google icloud imap collega",
          onSearch: true,
          run: () => mail.openWizard(),
        },
        ...(
          [
            ["light", "Tema chiaro", Sun],
            ["dark", "Tema scuro", Moon],
            ["system", "Tema del sistema", SunMoon],
          ] as const
        ).map(([theme, label, icon]): CommandItem => ({
          id: `theme:${theme}`,
          label,
          icon,
          words: "aspetto colore",
          onSearch: true,
          run: () => setAppearance({ theme }),
        })),
        {
          id: "density",
          label: "Lista comoda",
          icon: Contrast,
          words: "densità righe",
          onSearch: true,
          run: () => setAppearance({ density: "comfortable" }),
        },
        {
          id: "density-compact",
          label: "Lista compatta",
          icon: ArrowLeftRight,
          words: "densità righe",
          onSearch: true,
          run: () => setAppearance({ density: "compact" }),
        },
        ...SETTINGS.map((s): CommandItem => ({
          id: `settings:${s.id}`,
          label: `Impostazioni: ${s.label}`,
          icon: s.icon,
          words: "preferenze",
          onSearch: true,
          run: () => mail.setSettingsOpen(true, s.id),
        })),
        ...SETTINGS_INDEX.map(({ section, label, words }): CommandItem => {
          const { label: where, icon } = SETTINGS.find((s) => s.id === section)!;
          return {
            id: `setting:${section}:${label}`,
            label,
            icon,
            words: `impostazioni ${where} ${words ?? ""}`,
            hint: `Impostazioni · ${where}`,
            onSearch: true,
            run: () => mail.setSettingsOpen(true, section, label),
          };
        }),
      ],
    });
    return out;
  }, [
    run,
    actions,
    section,
    folderId,
    accounts,
    hasAgents,
    stopAgents,
    folders,
    templates,
    people,
    selectedContact,
    setAppearance,
    withAi,
  ]);

  /** What the text itself finds: people, events, and the mail to search. */
  const found = useMemo((): CommandGroup[] => {
    const text = query.trim();
    if (text.length < 2) return [];
    const persons = searchPeople(people, text)
      .filter((p) => p.emails.length > 0)
      .slice(0, 5)
      .map((p): CommandItem => ({
        id: `person:${p.id}`,
        label: p.name,
        visual: (
          <SenderAvatar
            person={{ name: p.name, email: p.emails[0]!.value }}
            picture={pictureOf(p)}
            size={24}
          />
        ),
        hint: p.emails[0]!.value,
        run: () => {
          useMail.getState().setSection("contacts");
          useContactsUi.getState().setQuery("");
          useContactsUi.getState().select(p.id);
        },
      }));
    const appointments = events.slice(0, 5).map((e): CommandItem => ({
      id: `event:${keyOfEvent(e)}`,
      label: e.summary || "Senza titolo",
      visual: (
        <span
          className="size-3 rounded-[4px]"
          style={{ background: calendars.find((c) => c.id === e.calendarId)?.color }}
        />
      ),
      hint: whenText(e),
      run: () => {
        useMail.getState().setSection("calendar");
        const calendar = useCalendar.getState();
        calendar.setDay(daysOf(e)[0]);
        if (e.editable) calendar.edit({ kind: "event", id: e.id, at: e.at });
      },
    }));
    return [
      // Whole sentences are for the AI.
      {
        heading: "AI",
        items: withAi
          ? [
              {
                id: "ask-ai",
                label: `Chiedi all'AI: «${text}»`,
                icon: Sparkles,
                magic: true,
                stays: true,
                run: () => useMail.getState().setCommander(true, text, true),
              },
            ]
          : [],
      },
      { heading: "Contatti", items: persons },
      { heading: "Eventi", items: appointments },
      {
        heading: "Cerca",
        items: [
          {
            id: "search-mail",
            label: `Cerca «${text}» nella posta`,
            icon: Search,
            run: () => {
              const mail = useMail.getState();
              mail.setSection("mail");
              mail.setSearch(text);
            },
          },
        ],
      },
    ].filter((g) => g.items.length > 0);
  }, [query, people, events, calendars, withAi]);

  return { groups, found };
}
