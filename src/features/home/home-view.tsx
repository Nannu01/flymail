/** The Home: what matters today, instead of the whole inbox (docs/UI_SPEC.md §10.1). */
import { ArrowRight, CalendarCheck, Inbox, Palette, PenLine, Sparkles, Video } from "lucide-react";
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
  useMailAccounts,
  useSectionThreads,
  useSnoozed,
} from "@/features/mail/data";
import { snoozeWhen } from "@/features/mail/snooze";
import { useMail } from "@/features/mail/store";
import { toSummary, type ThreadSummary } from "@/features/mail/types";
import { accountColorCss } from "@/lib/colors";
import { listDate } from "@/lib/format";
import type { HomeCard } from "@/lib/bindings";
import { useSettings } from "@/lib/settings";
import { displayKeys, keysFor } from "@/lib/shortcuts";
import { openExternal } from "@/lib/tauri";
import { useEffectiveTheme } from "@/lib/theme";
import { cn } from "@/lib/utils";

import { Backdrop } from "./backdrop";
import { greeting, momentOf, summary } from "./greeting";

const DATE = new Intl.DateTimeFormat("it-IT", { weekday: "long", day: "numeric", month: "long" });
/** How far the calendar looks. */
const DAYS_AHEAD = 7;

function openThread(t: ThreadSummary, folder: string) {
  const mail = useMail.getState();
  mail.setFolder(folder);
  mail.select(t.id);
}

export function HomeSection() {
  const now = useNow();
  const { accounts } = useAccounts();
  const mailAccounts = useMailAccounts().accounts;
  const folders = useFolders();
  const inbox = folders.find((f) => f.key === "all:inbox");
  const { home, shortcuts } = useSettings();
  const theme = useEffectiveTheme();
  const { rows } = home;
  const counts = useCategoryCounts(inbox);
  const people = useSectionThreads(inbox, "people", "unread", rows);
  const read = useSectionThreads(inbox, "people", "read", rows);
  const starredFolder = folders.find((f) => f.key === "all:starred");
  const starred = useSectionThreads(starredFolder, null, "all", rows);
  const waiting = useSnoozed();
  const reminders = useMemo(
    () =>
      waiting
        .map(toSummary)
        .sort((a, b) => (a.snoozedUntil ?? 0) - (b.snoozedUntil ?? 0))
        .slice(0, rows),
    [waiting, rows],
  );
  const unread = counts.get("people")?.unread ?? people.length;
  const commandKey = keysFor("commands", shortcuts.custom)[0];
  const setCommander = useMail((s) => s.setCommander);
  const setFolder = useMail((s) => s.setFolder);
  const openSettings = useMail((s) => s.setSettingsOpen);
  const today = startOfDay(now).getTime();
  const { events } = useEvents(new Date(today), addDays(new Date(today), DAYS_AHEAD - 1));
  const coming = useMemo(() => events.filter((e) => e.allDay || e.end > now), [events, now]);
  const later = coming.filter((e) => !e.allDay && touches(e, new Date(today)));

  const cards: Record<HomeCard, React.ReactNode> = {
    mail: (
      <Messages
        threads={people}
        read={read.slice(0, Math.max(0, rows - people.length))}
        inbox={mailAccounts.length > 1 ? "Inbox unificata" : "Posta in arrivo"}
      />
    ),
    calendar: <Coming events={coming} now={now} rows={rows} />,
    // Nothing there, nothing to show.
    starred: starred.length > 0 && <Starred threads={starred} />,
    reminders: reminders.length > 0 && <Reminders threads={reminders} />,
    counters: <Counters counts={counts} />,
  };
  const shown = home.cards.filter((c) => c.shown && cards[c.card]).map((c) => c.card);
  const card = (c: HomeCard) => (
    <div key={c} className={cn("min-w-0", c === "counters" && "lg:col-span-full")}>
      {cards[c]}
    </div>
  );

  return (
    <section
      aria-label="Home"
      className="group/home relative h-full overflow-hidden rounded-island border shadow-island"
    >
      <Backdrop id={home[theme]} theme={theme} moment={momentOf(now)} />
      <div className="relative h-full overflow-y-auto">
        <div data-tauri-drag-region className="absolute inset-x-0 top-0 h-12" />
        <Button
          variant="ghost"
          size="icon-sm"
          className="absolute top-3 right-3 text-muted-foreground"
          aria-label="Personalizza la Home"
          title="Personalizza la Home"
          onClick={() => openSettings(true, "home")}
        >
          <Palette />
        </Button>
        <div
          className={cn(
            "mx-auto flex min-h-full flex-col px-8 pt-16 pb-10",
            home.layout === "single" ? "max-w-3xl" : "max-w-6xl",
          )}
        >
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

          <div
            data-home-layout={home.layout}
            className={cn(
              "grid flex-1 content-start items-start gap-4 pt-9",
              home.layout === "columns" && "lg:grid-cols-2",
              home.layout === "side" && shown.length > 1 && "lg:grid-cols-[3fr_2fr]",
            )}
          >
            {home.layout === "side" ? (
              <>
                {shown.slice(0, 1).map(card)}
                <div className="flex min-w-0 flex-col gap-4">{shown.slice(1).map(card)}</div>
              </>
            ) : (
              shown.map(card)
            )}
          </div>
        </div>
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

function Empty({
  icon: Icon,
  short = false,
  children,
}: {
  icon: typeof Inbox;
  /** Something else follows. */
  short?: boolean;
  children: React.ReactNode;
}) {
  if (short) return <p className="px-2 py-2 text-sm text-muted-foreground">{children}</p>;
  return (
    <div className="flex min-h-32 flex-1 flex-col items-center justify-center gap-2 text-center text-sm text-muted-foreground">
      <Icon className="size-7" strokeWidth={1.25} />
      {children}
    </div>
  );
}

function MailRow({ thread: t, folder = "all:inbox" }: { thread: ThreadSummary; folder?: string }) {
  const { accounts } = useAccounts();
  const account = accounts.find((a) => a.id === t.accountId);
  const from = t.participants[0]!;
  return (
    <li>
      <button
        type="button"
        onClick={() => openThread(t, folder)}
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
            <span className={cn("min-w-0 flex-1 truncate text-sm", t.unread && "font-semibold")}>
              {from.name}
            </span>
            <span
              className={cn(
                "shrink-0 text-xs tabular",
                t.snoozedUntil ? "text-later" : "text-muted-foreground",
              )}
            >
              {t.snoozedUntil ? snoozeWhen(t.snoozedUntil) : listDate(t.lastMessageAt)}
            </span>
          </span>
          <span className="block truncate text-sm">{t.subject}</span>
          <span className="block truncate text-xs text-muted-foreground">{t.snippet}</span>
        </span>
      </button>
    </li>
  );
}

const goTo = (folder: string) => () => useMail.getState().setFolder(folder);

/** New messages from people, then the last ones read. */
function Messages({
  threads,
  read,
  inbox,
}: {
  threads: ThreadSummary[];
  read: ThreadSummary[];
  inbox: string;
}) {
  return (
    <Card title="Da leggere" action={<More onClick={goTo("all:inbox")}>Vai a {inbox}</More>}>
      {threads.length === 0 ? (
        <Empty icon={Inbox} short={read.length > 0}>
          Nessun messaggio nuovo dalle persone.
        </Empty>
      ) : (
        <ul>
          {threads.map((t) => (
            <MailRow key={t.id} thread={t} />
          ))}
        </ul>
      )}
      {read.length > 0 && (
        <>
          <h3 className="px-2 pt-3 pb-1 text-xs font-medium text-muted-foreground">Già letti</h3>
          <ul>
            {read.map((t) => (
              <MailRow key={t.id} thread={t} />
            ))}
          </ul>
        </>
      )}
    </Card>
  );
}

function Starred({ threads }: { threads: ThreadSummary[] }) {
  return (
    <Card title="Speciali" action={<More onClick={goTo("all:starred")}>Vai a Speciali</More>}>
      <ul>
        {threads.map((t) => (
          <MailRow key={t.id} thread={t} folder="all:starred" />
        ))}
      </ul>
    </Card>
  );
}

function Reminders({ threads }: { threads: ThreadSummary[] }) {
  return (
    <Card
      title="Ricorda dopo"
      action={<More onClick={goTo("all:snoozed")}>Vai a Ricorda dopo</More>}
    >
      <ul>
        {threads.map((t) => (
          <MailRow key={t.id} thread={t} folder="all:snoozed" />
        ))}
      </ul>
    </Card>
  );
}

/** The rest of today and the days after, up to a number of events. */
function Coming({ events, now, rows }: { events: Occurrence[]; now: number; rows: number }) {
  const { calendars } = useCalendars();
  const today = startOfDay(now);
  const next = events.find((e) => !e.allDay && e.status !== "cancelled");
  const openCalendar = () => {
    useMail.getState().setSection("calendar");
    useCalendar.getState().setDay(today);
  };
  const days: { day: Date; events: Occurrence[] }[] = [];
  let left = rows;
  for (let i = 0; i < DAYS_AHEAD && left > 0; i++) {
    const day = addDays(today, i);
    const found = events.filter((e) => touches(e, day)).slice(0, left);
    if (found.length > 0) days.push({ day, events: found });
    left -= found.length;
  }
  return (
    <Card title="Prossimi impegni" action={<More onClick={openCalendar}>Vai a Calendario</More>}>
      {days.length === 0 ? (
        <Empty icon={CalendarCheck}>Niente in programma per una settimana.</Empty>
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
    <div className="flex flex-wrap justify-center gap-2 pt-2">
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
