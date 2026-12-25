/** The Home: what matters today, instead of the whole inbox (docs/UI_SPEC.md §10.1). */
import {
  AlarmClock,
  ArrowRight,
  CalendarCheck,
  Inbox,
  PenLine,
  Sparkles,
  Video,
} from "lucide-react";
import { useMemo } from "react";

import { SenderAvatar } from "@/components/mail/sender-avatar";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { AgendaRow } from "@/features/calendar/agenda-view";
import { useCalendars, useEvents, type Occurrence } from "@/features/calendar/data";
import { useNow } from "@/features/calendar/now";
import { keyOfEvent, useCalendar } from "@/features/calendar/store";
import {
  addDays,
  capital,
  dayText,
  startOfDay,
  timeText,
  touches,
  untilText,
} from "@/features/calendar/time";
import { useDrafts } from "@/features/compose/data";
import { CATEGORY_INFO, CATEGORY_ORDER } from "@/features/mail/categories";
import {
  useAccounts,
  useCategoryCounts,
  useFolders,
  useSectionThreads,
  useSnoozed,
} from "@/features/mail/data";
import { snoozeWhen } from "@/features/mail/snooze";
import { useMail } from "@/features/mail/store";
import { toSummary, type ThreadSummary } from "@/features/mail/types";
import { accountColorCss } from "@/lib/colors";
import { listDate } from "@/lib/format";
import { useSettings } from "@/lib/settings";
import { displayKeys, keysFor } from "@/lib/shortcuts";
import { openExternal } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { greeting, momentOf, summary } from "./greeting";

const DATE = new Intl.DateTimeFormat("it-IT", { weekday: "long", day: "numeric", month: "long" });
const SHOWN = 5;

function openThread(t: ThreadSummary) {
  const mail = useMail.getState();
  mail.setFolder("all:inbox");
  mail.select(t.id);
}

export function HomeSection() {
  const now = useNow();
  const { accounts } = useAccounts();
  const inbox = useFolders().find((f) => f.key === "all:inbox");
  const counts = useCategoryCounts(inbox);
  const people = useSectionThreads(inbox, "people", "unread", SHOWN);
  const unread = counts.get("people")?.unread ?? people.length;
  const { custom } = useSettings().shortcuts;
  const commandKey = keysFor("commands", custom)[0];
  const setCommander = useMail((s) => s.setCommander);
  const setFolder = useMail((s) => s.setFolder);
  const today = startOfDay(now).getTime();
  const { events } = useEvents(new Date(today), addDays(new Date(today), 1));
  const coming = useMemo(() => events.filter((e) => e.allDay || e.end > now), [events, now]);
  const later = coming.filter((e) => !e.allDay && touches(e, new Date(today)));

  return (
    <section
      aria-label="Home"
      data-moment={momentOf(now)}
      className="home-sky relative h-full overflow-y-auto rounded-island border shadow-island"
    >
      <div data-tauri-drag-region className="absolute inset-x-0 top-0 h-12" />
      <div className="mx-auto flex min-h-full max-w-5xl flex-col px-8 pt-16 pb-10">
        <header className="flex flex-col items-center gap-1 text-center">
          <p className="text-sm font-medium text-muted-foreground">{capital(DATE.format(now))}</p>
          <h1 className="font-display text-4xl font-semibold tracking-tight">
            {greeting(now, accounts[0]?.displayName)}
          </h1>
          <p className="pt-1 text-base text-muted-foreground">{summary(unread, later.length)}</p>
          <div className="flex flex-wrap justify-center gap-2 pt-5">
            <button
              type="button"
              onClick={() => setCommander(true)}
              className="flex h-9 w-80 items-center gap-2 rounded-full border bg-island/70 px-4 text-sm text-muted-foreground backdrop-blur hover:text-foreground"
            >
              <Sparkles className="size-4" strokeWidth={1.75} />
              Che cosa vuoi fare?
              {commandKey && <Kbd className="ml-auto">{displayKeys(commandKey)}</Kbd>}
            </button>
            <Button className="rounded-full px-5" onClick={() => setFolder("all:inbox")}>
              <Inbox /> Posta in arrivo
            </Button>
          </div>
        </header>

        <div className="grid flex-1 content-start gap-4 pt-9 lg:grid-cols-2">
          <Messages threads={people} total={unread} />
          <Today events={coming} now={now} />
        </div>
        <Counters counts={counts} />
      </div>
    </section>
  );
}

function Card({
  title,
  action,
  children,
}: {
  title: string;
  action?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <section
      aria-label={title}
      className="flex min-w-0 flex-col rounded-2xl border bg-island/80 p-3 backdrop-blur-xl"
    >
      <header className="flex h-8 items-center px-2">
        <h2 className="mr-auto text-sm font-semibold">{title}</h2>
        {action}
      </header>
      {children}
    </section>
  );
}

function More({ onClick, children }: { onClick: () => void; children: React.ReactNode }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="flex items-center gap-1 rounded-full px-2 py-0.5 text-xs text-muted-foreground hover:bg-hover hover:text-foreground"
    >
      {children} <ArrowRight className="size-3" />
    </button>
  );
}

function Empty({ icon: Icon, children }: { icon: typeof Inbox; children: React.ReactNode }) {
  return (
    <div className="flex min-h-32 flex-1 flex-col items-center justify-center gap-2 text-center text-sm text-muted-foreground">
      <Icon className="size-7" strokeWidth={1.25} />
      {children}
    </div>
  );
}

/** New messages from people, and what the user asked to be reminded of. */
function Messages({ threads, total }: { threads: ThreadSummary[]; total: number }) {
  const { accounts } = useAccounts();
  const now = useNow();
  const waiting = useSnoozed();
  const due = useMemo(
    () =>
      waiting
        .map(toSummary)
        .filter((t) => (t.snoozedUntil ?? 0) < startOfDay(now).getTime() + 86_400_000),
    [waiting, now],
  );
  const inCategory = () => {
    const mail = useMail.getState();
    mail.setFolder("all:inbox");
    mail.setCategory("people");
  };
  return (
    <Card
      title="Da leggere"
      action={
        total > threads.length && (
          <More onClick={inCategory}>Tutti ({total.toLocaleString("it-IT")})</More>
        )
      }
    >
      {threads.length === 0 && due.length === 0 ? (
        <Empty icon={Inbox}>Nessun messaggio nuovo dalle persone.</Empty>
      ) : (
        <ul className="flex flex-col">
          {threads.map((t) => {
            const account = accounts.find((a) => a.id === t.accountId);
            const from = t.participants[0]!;
            return (
              <li key={t.id}>
                <button
                  type="button"
                  onClick={() => openThread(t)}
                  className="flex w-full items-center gap-3 rounded-lg px-2 py-2 text-left hover:bg-hover"
                >
                  <SenderAvatar
                    person={from}
                    size={36}
                    style={
                      account && {
                        boxShadow: `0 0 0 2px var(--island), 0 0 0 3.5px ${accountColorCss(account.color)}`,
                      }
                    }
                  />
                  <span className="min-w-0 flex-1">
                    <span className="flex items-baseline gap-2">
                      <span className="min-w-0 flex-1 truncate text-sm font-semibold">
                        {from.name}
                      </span>
                      <span className="shrink-0 text-xs text-muted-foreground tabular">
                        {listDate(t.lastMessageAt)}
                      </span>
                    </span>
                    <span className="block truncate text-sm">{t.subject}</span>
                    <span className="block truncate text-xs text-muted-foreground">
                      {t.snippet}
                    </span>
                  </span>
                </button>
              </li>
            );
          })}
          {due.map((t) => (
            <li key={t.id}>
              <button
                type="button"
                onClick={() => {
                  const mail = useMail.getState();
                  mail.setFolder("all:snoozed");
                  mail.select(t.id);
                }}
                className="flex w-full items-center gap-3 rounded-lg px-2 py-2 text-left hover:bg-hover"
              >
                <span className="flex size-9 shrink-0 items-center justify-center rounded-full bg-later/12 text-later">
                  <AlarmClock className="size-4.5" strokeWidth={1.75} />
                </span>
                <span className="min-w-0 flex-1 truncate text-sm">{t.subject}</span>
                <span className="shrink-0 text-xs text-later tabular">
                  {snoozeWhen(t.snoozedUntil!)}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

/** The rest of today, then tomorrow. */
function Today({ events, now }: { events: Occurrence[]; now: number }) {
  const { calendars } = useCalendars();
  const today = startOfDay(now);
  const tomorrow = addDays(today, 1);
  const next = events.find((e) => !e.allDay && e.status !== "cancelled");
  const openCalendar = () => {
    useMail.getState().setSection("calendar");
    useCalendar.getState().setDay(today);
  };
  const days = [today, tomorrow]
    .map((d) => ({ day: d, events: events.filter((e) => touches(e, d)).slice(0, SHOWN) }))
    .filter((g) => g.events.length > 0);
  return (
    <Card title="Prossimi impegni" action={<More onClick={openCalendar}>Calendario</More>}>
      {days.length === 0 ? (
        <Empty icon={CalendarCheck}>Niente in programma fino a domani.</Empty>
      ) : (
        <div className="flex flex-col gap-2">
          {next?.conferenceUrl && next.start - now < 15 * 60_000 && (
            <Button
              size="sm"
              className="mx-2 justify-start"
              onClick={() => openExternal(next.conferenceUrl!)}
            >
              <Video /> Partecipa a «{next.summary || "Senza titolo"}» ({timeText(next.start)})
            </Button>
          )}
          {days.map((g) => (
            <div key={g.day.getTime()}>
              <h3 className="px-2 pt-1 text-xs font-medium text-muted-foreground">
                {dayText(g.day, new Date(now))}
              </h3>
              <ul>
                {g.events.map((e) => (
                  <li key={keyOfEvent(e)}>
                    <AgendaRow
                      event={e}
                      calendar={calendars.find((c) => c.id === e.calendarId)}
                      id={`${keyOfEvent(e)}@home${g.day.getTime()}`}
                      trailing={
                        e === next && (
                          <span className="shrink-0 rounded-full bg-selection px-2 py-0.5 text-xs font-medium text-primary empty:hidden">
                            {untilText(e.start, e.end, now)}
                          </span>
                        )
                      }
                    />
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      )}
    </Card>
  );
}

/** Everything else, as numbers: nothing asks for attention by itself. */
function Counters({ counts }: { counts: ReturnType<typeof useCategoryCounts> }) {
  const drafts = useDrafts().length;
  const go = (category: (typeof CATEGORY_ORDER)[number]) => {
    const mail = useMail.getState();
    mail.setFolder("all:inbox");
    mail.setCategory(category);
  };
  const chip = (key: string, label: string, n: number, Icon: typeof Inbox, onClick: () => void) => (
    <button
      key={key}
      type="button"
      onClick={onClick}
      className={cn(
        "flex h-9 items-center gap-2 rounded-full border bg-island/70 px-3.5 text-sm backdrop-blur hover:bg-hover",
        n === 0 && "text-muted-foreground",
      )}
    >
      <Icon className="size-4 text-muted-foreground" strokeWidth={1.75} />
      {label}
      <span className="font-semibold tabular">{n.toLocaleString("it-IT")}</span>
    </button>
  );
  return (
    <div className="flex flex-wrap justify-center gap-2 pt-6">
      {CATEGORY_ORDER.filter((c) => c !== "people").map((c) =>
        chip(c, CATEGORY_INFO[c].label, counts.get(c)?.unread ?? 0, CATEGORY_INFO[c].icon, () =>
          go(c),
        ),
      )}
      {drafts > 0 &&
        chip("drafts", "Bozze", drafts, PenLine, () => useMail.getState().setFolder("all:drafts"))}
    </div>
  );
}
