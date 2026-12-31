/** The Home: what matters today, instead of the whole inbox (docs/UI_SPEC.md §10.1). */
import {
  AlarmClock,
  ArrowRight,
  CalendarCheck,
  CalendarDays,
  Command,
  Inbox,
  PenLine,
  Sparkles,
  Star,
  Video,
} from "lucide-react";
import { useMemo, useState } from "react";

import { SenderAvatar } from "@/components/mail/sender-avatar";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { AgendaRow } from "@/features/calendar/agenda-view";
import { useCalendars, useEvents, type Occurrence } from "@/features/calendar/data";
import { Brief, BriefButton } from "@/features/ai/brief";
import { useAi } from "@/features/ai/data";
import { AiButton } from "@/features/ai/spark";
import { useNow } from "@/features/calendar/now";
import { keyOfEvent, useCalendar } from "@/features/calendar/store";
import {
  addDays,
  callNow,
  capital,
  dayText,
  nextUp,
  startOfDay,
  timeText,
  touches,
  untilText,
} from "@/features/calendar/time";
import { CATEGORY_INFO, CATEGORY_ORDER } from "@/features/mail/categories";
import {
  useAccounts,
  useCategoryCounts,
  useFolders,
  useMailAccounts,
  useCategoryThreads,
  useSectionThreads,
  useSnoozed,
} from "@/features/mail/data";
import { snoozeWhen } from "@/features/mail/snooze";
import { useMail } from "@/features/mail/store";
import { toSummary, type ThreadSummary } from "@/features/mail/types";
import { accountColorCss } from "@/lib/colors";
import { listDate } from "@/lib/format";
import type { HomeCard } from "@/lib/bindings";
import { MenuButton } from "@/features/phone/menu-button";
import { usePhoneUi } from "@/features/phone/store";
import { isPhone } from "@/lib/platform";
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
/** The same, when the sections have no limit. */
const DAYS_FAR = 90;
/** Without a limit the lists grow by this much, as they scroll. */
const PAGE = 40;

function openThread(t: ThreadSummary, folder: string) {
  const mail = useMail.getState();
  mail.setFolder(folder);
  mail.select(t.id);
  usePhoneUi.getState().setFromHome(isPhone);
}

export function HomeSection() {
  const now = useNow();
  const { accounts } = useAccounts();
  const mailAccounts = useMailAccounts().accounts;
  const folders = useFolders();
  const inbox = folders.find((f) => f.key === "all:inbox");
  const { home, shortcuts } = useSettings();
  const theme = useEffectiveTheme();
  const endless = home.rows === 0;
  // How many of each card, so far.
  const [grown, setGrown] = useState<Partial<Record<HomeCard, number>>>({});
  const limit = (c: HomeCard) => (endless ? (grown[c] ?? PAGE) : home.rows);
  const more = (c: HomeCard, shown: number) =>
    endless && shown >= limit(c)
      ? () => setGrown((g) => ({ ...g, [c]: (g[c] ?? PAGE) + PAGE }))
      : undefined;
  const days = endless ? DAYS_FAR : DAYS_AHEAD;
  const counts = useCategoryCounts(inbox);
  const people = useCategoryThreads(inbox, home.unread, "unread", limit("mail"));
  const read = useCategoryThreads(inbox, home.read ? home.unread : [], "read", limit("mail"));
  const starredFolder = folders.find((f) => f.key === "all:starred");
  const starred = useSectionThreads(starredFolder, null, "all", limit("starred"));
  const waiting = useSnoozed();
  const reminders = useMemo(
    () =>
      waiting
        .map(toSummary)
        .sort((a, b) => (a.snoozedUntil ?? 0) - (b.snoozedUntil ?? 0))
        .slice(0, endless ? undefined : home.rows),
    [waiting, endless, home.rows],
  );
  const unread =
    counts.size > 0
      ? home.unread.reduce((n, c) => n + (counts.get(c)?.unread ?? 0), 0)
      : people.length;
  const ai = useAi();
  const commandKey = keysFor("commands", shortcuts.custom)[0];
  const setCommander = useMail((s) => s.setCommander);
  const setFolder = useMail((s) => s.setFolder);
  const today = startOfDay(now).getTime();
  const { events } = useEvents(new Date(today), addDays(new Date(today), days - 1));
  const coming = useMemo(() => events.filter((e) => e.allDay || e.end > now), [events, now]);
  const later = coming.filter((e) => !e.allDay && touches(e, new Date(today)));

  // What has something inside.
  const full: Record<HomeCard, boolean> = {
    brief: false,
    mail: people.length + read.length > 0,
    calendar: coming.length > 0,
    starred: starred.length > 0,
    reminders: reminders.length > 0,
    counters: true,
  };
  const card = (c: HomeCard) => {
    switch (c) {
      case "mail": {
        const old = read.slice(0, Math.max(0, limit(c) - people.length));
        return (
          <Messages
            key={c}
            threads={people}
            read={old}
            onEnd={more(c, people.length + old.length)}
            onlyPeople={home.unread.length === 1 && home.unread[0] === "people"}
            inbox={mailAccounts.length > 1 ? "Inbox unificata" : "Posta in arrivo"}
          />
        );
      }
      case "calendar":
        return (
          <Coming
            key={c}
            events={coming}
            now={now}
            rows={limit(c)}
            days={days}
            onEnd={more(c, coming.length)}
          />
        );
      case "starred":
        return <Starred key={c} threads={starred} onEnd={more(c, starred.length)} />;
      case "reminders":
        return <Reminders key={c} threads={reminders} />;
      case "brief":
      case "counters":
        return null;
    }
  };
  const chosen = home.cards.filter((c) => c.shown);
  const shown = chosen
    .map((c) => c.card)
    .filter((c) => c !== "counters" && c !== "brief" && (home.empty || full[c]));
  const withBrief = chosen.some((c) => c.card === "brief");
  const side = home.layout === "side" && shown.length > 1;

  return (
    <section
      aria-label="Home"
      className={cn(
        "group/home relative h-full overflow-hidden rounded-island phone:rounded-none phone:pt-[var(--inset-top)]",
        // Otherwise the backdrop is already behind the whole window.
        !home.everywhere && "border shadow-island phone:border-0 phone:shadow-none",
      )}
    >
      {!home.everywhere && <Backdrop alive id={home[theme]} theme={theme} moment={momentOf(now)} />}
      <div data-tauri-drag-region className="absolute inset-x-0 top-0 h-12" />
      <MenuButton className="absolute top-[calc(var(--inset-top)+0.5rem)] left-4 z-10" />
      {/* The page never scrolls: what is long scrolls inside its card. Not on a phone, where the
          cards are one under the other. */}
      <div
        className={cn(
          "@container relative mx-auto flex h-full flex-col gap-6 px-8 pt-14 pb-6 [@media(max-height:760px)]:gap-4 [@media(max-height:760px)]:pt-10 phone:gap-4 phone:overflow-y-auto phone:px-3 phone:pt-14 phone:pb-22",
          home.layout === "single" ? "max-w-3xl" : "max-w-6xl",
        )}
      >
        <header className="flex shrink-0 flex-col items-center gap-1 text-center">
          <p className="text-sm font-medium text-muted-foreground [@media(max-height:620px)]:hidden">
            {capital(DATE.format(now))}
          </p>
          <h1 className="font-display text-4xl font-semibold tracking-tight phone:text-3xl [@media(max-height:760px)]:text-3xl">
            {greeting(now, accounts[0]?.displayName)}
          </h1>
          <p className="pt-1 text-base text-muted-foreground">{summary(unread, later.length)}</p>
          <div className="flex flex-wrap justify-center gap-2 pt-4 phone:w-full [@media(max-height:760px)]:pt-2">
            <button
              type="button"
              onClick={() => setCommander(true)}
              className="flex h-9 w-80 items-center phone:h-11 phone:w-full gap-2 rounded-full border bg-island px-4 text-sm text-muted-foreground transition-colors hover:bg-hover hover:text-foreground"
            >
              <Command className="size-4" strokeWidth={1.75} />
              Che cosa vuoi fare?
              {commandKey && <Kbd className="ml-auto">{displayKeys(commandKey)}</Kbd>}
            </button>
            {ai.shown && !isPhone && (
              <AiButton className="px-4" onClick={() => setCommander(true, "", true)}>
                <Sparkles /> Chiedi all'AI
              </AiButton>
            )}
            {withBrief && <BriefButton day={today} />}
            <Button
              className="rounded-full px-5 phone:hidden"
              onClick={() => setFolder("all:inbox")}
            >
              <Inbox /> Posta in arrivo
            </Button>
          </div>
        </header>

        {withBrief && <Brief day={today} />}

        {shown.length === 0 ? (
          <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 text-center text-muted-foreground">
            <CalendarCheck className="size-9" strokeWidth={1.1} />
            <p className="text-sm">Non c'è altro da vedere, per ora.</p>
          </div>
        ) : (
          <div
            data-home-layout={home.layout}
            className={cn(
              // Each row is as tall as what it holds, until together they fill the page.
              "cards-in grid min-h-0 flex-1 auto-rows-[minmax(0,max-content)] gap-4 phone:flex-none",
              home.layout === "columns" && shown.length > 1 && "@2xl:grid-cols-2",
              // An odd one would leave a hole: the first is as tall as two.
              home.layout === "columns" &&
                shown.length > 1 &&
                shown.length % 2 === 1 &&
                "@2xl:[&>:first-child]:row-span-2",
              side && "@2xl:auto-rows-[minmax(0,1fr)] @2xl:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]",
            )}
          >
            {side ? (
              <>
                {shown.slice(0, 1).map(card)}
                {/* Together as tall as the first: short ones grow, long ones scroll. */}
                <div className="contents @2xl:grid @2xl:min-h-0 @2xl:auto-rows-[minmax(0,auto)] @2xl:gap-4">
                  {shown.slice(1).map(card)}
                </div>
              </>
            ) : (
              shown.map(card)
            )}
          </div>
        )}
        {chosen.some((c) => c.card === "counters") && <Counters counts={counts} />}
      </div>
    </section>
  );
}

function Card({
  title,
  icon: Icon,
  tone = "text-primary",
  action,
  onEnd,
  children,
}: {
  title: string;
  icon: typeof Inbox;
  tone?: string;
  action?: React.ReactNode;
  /** There is more: called when the end is near. */
  onEnd?: () => void;
  children: React.ReactNode;
}) {
  return (
    <section
      aria-label={title}
      className="flex max-h-full min-h-0 min-w-0 flex-col rounded-2xl border bg-island pt-3 shadow-island phone:max-h-[70vh]"
    >
      <header className="flex h-8 shrink-0 items-center gap-2 px-5">
        <Icon className={cn("size-4 shrink-0", tone)} strokeWidth={2} />
        <h2 className="mr-auto truncate text-sm font-semibold">{title}</h2>
        {action}
      </header>
      <div
        // With the keyboard too, when there is nothing to stop on.
        tabIndex={-1}
        onScroll={(e) => {
          const { scrollTop, clientHeight, scrollHeight } = e.currentTarget;
          if (scrollHeight - scrollTop - clientHeight < 600) onEnd?.();
        }}
        className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-3 pb-3 phone:overscroll-auto phone:px-2"
      >
        {children}
      </div>
    </section>
  );
}

function More({ onClick, children }: { onClick: () => void; children: React.ReactNode }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-xs text-muted-foreground hover:bg-hover hover:text-foreground"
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

function MailRow({
  thread: t,
  folder = "all:inbox",
  category = false,
}: {
  thread: ThreadSummary;
  folder?: string;
  /** Tells newsletters and the like from people. */
  category?: boolean;
}) {
  const { accounts } = useAccounts();
  const account = accounts.find((a) => a.id === t.accountId);
  const from = t.participants[0]!;
  const { icon: Icon, label, tone } = CATEGORY_INFO[t.category];
  const reminder = folder === "all:snoozed";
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
            {category && (
              <Icon
                role="img"
                aria-label={label}
                className={cn("size-3.5 shrink-0 self-center", tone)}
                strokeWidth={2}
              />
            )}
            <span
              className={cn(
                "shrink-0 text-xs tabular",
                t.snoozedUntil !== null && (reminder || t.reminded || !t.waitingReply)
                  ? "text-later"
                  : "text-muted-foreground",
              )}
            >
              {t.snoozedUntil === null || (t.waitingReply && !t.reminded && !reminder)
                ? listDate(t.lastMessageAt)
                : t.waitingReply && t.reminded
                  ? "Nessuna risposta"
                  : `${t.waitingReply ? "Se non rispondono, " : ""}${snoozeWhen(t.snoozedUntil)}`}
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

/** New messages, then the last ones read. */
function Messages({
  threads,
  read,
  onlyPeople,
  inbox,
  onEnd,
}: {
  threads: ThreadSummary[];
  read: ThreadSummary[];
  onlyPeople: boolean;
  inbox: string;
  onEnd?: () => void;
}) {
  return (
    <Card
      onEnd={onEnd}
      icon={Inbox}
      title="Da leggere"
      action={<More onClick={goTo("all:inbox")}>Vai a {inbox}</More>}
    >
      {threads.length === 0 ? (
        <Empty icon={Inbox} short={read.length > 0}>
          {onlyPeople ? "Nessun messaggio nuovo dalle persone." : "Nessun messaggio nuovo."}
        </Empty>
      ) : (
        <ul>
          {threads.map((t) => (
            <MailRow key={t.id} thread={t} category={!onlyPeople} />
          ))}
        </ul>
      )}
      {read.length > 0 && (
        <>
          <h3 className="px-2 pt-3 pb-1 text-xs font-medium text-muted-foreground">Già letti</h3>
          <ul>
            {read.map((t) => (
              <MailRow key={t.id} thread={t} category={!onlyPeople} />
            ))}
          </ul>
        </>
      )}
    </Card>
  );
}

function Starred({ threads, onEnd }: { threads: ThreadSummary[]; onEnd?: () => void }) {
  return (
    <Card
      onEnd={onEnd}
      icon={Star}
      tone="text-warning"
      title="Speciali"
      action={<More onClick={goTo("all:starred")}>Vai a Speciali</More>}
    >
      {threads.length === 0 && <Empty icon={Star}>Nessun messaggio speciale.</Empty>}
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
      icon={AlarmClock}
      tone="text-later"
      title="Ricorda dopo"
      action={<More onClick={goTo("all:snoozed")}>Vai a Ricorda dopo</More>}
    >
      {threads.length === 0 && <Empty icon={AlarmClock}>Niente da ricordare.</Empty>}
      <ul>
        {threads.map((t) => (
          <MailRow key={t.id} thread={t} folder="all:snoozed" />
        ))}
      </ul>
    </Card>
  );
}

/** The rest of today and the days after, up to a number of events. */
function Coming({
  events,
  now,
  rows,
  days: ahead,
  onEnd,
}: {
  events: Occurrence[];
  now: number;
  rows: number;
  days: number;
  onEnd?: () => void;
}) {
  const { calendars } = useCalendars();
  const today = startOfDay(now);
  const next = nextUp(events, now);
  const call = callNow(events, now);
  const openCalendar = () => {
    useMail.getState().setSection("calendar");
    useCalendar.getState().setDay(today);
  };
  const days: { day: Date; events: Occurrence[] }[] = [];
  let left = rows;
  for (let i = 0; i < ahead && left > 0; i++) {
    const day = addDays(today, i);
    const found = events.filter((e) => touches(e, day)).slice(0, left);
    if (found.length > 0) days.push({ day, events: found });
    left -= found.length;
  }
  return (
    <Card
      onEnd={onEnd}
      icon={CalendarDays}
      title="Prossimi impegni"
      action={<More onClick={openCalendar}>Vai a Calendario</More>}
    >
      {days.length === 0 ? (
        <Empty icon={CalendarCheck}>
          {ahead > DAYS_AHEAD
            ? "Niente in programma per tre mesi."
            : "Niente in programma per una settimana."}
        </Empty>
      ) : (
        <div className="flex flex-col gap-2">
          {call && (
            <Button
              size="sm"
              className="mx-2 justify-start"
              onClick={() => openExternal(call.conferenceUrl!)}
            >
              <Video /> Partecipa a «{call.summary || "Senza titolo"}» ({timeText(call.start)})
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
                      day={g.day}
                      calendar={calendars.find((c) => c.id === e.calendarId)}
                      id={`${keyOfEvent(e)}@home${g.day.getTime()}`}
                      trailing={
                        // Once, for an event of several days.
                        e === next &&
                        g === days[0] && (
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
  const drafts = useFolders().find((f) => f.key === "all:drafts")?.total ?? 0;
  const go = (category: (typeof CATEGORY_ORDER)[number]) => {
    const mail = useMail.getState();
    mail.setFolder("all:inbox");
    mail.setCategory(category);
  };
  const chip = (
    key: string,
    { label, icon: Icon, tone }: { label: string; icon: typeof Inbox; tone: string },
    n: number,
    onClick: () => void,
  ) => (
    <button
      key={key}
      type="button"
      onClick={onClick}
      className={cn(
        "flex h-9 items-center gap-2 rounded-full border bg-island px-3.5 text-sm transition-colors hover:bg-hover",
        n === 0 && "text-muted-foreground",
      )}
    >
      {/* Colored only when there is something. */}
      <Icon
        className={cn("size-4", n > 0 ? tone : "text-muted-foreground")}
        strokeWidth={n > 0 ? 2 : 1.75}
      />
      {label}
      <span className="font-semibold tabular">{n.toLocaleString("it-IT")}</span>
    </button>
  );
  return (
    <div className="flex shrink-0 flex-wrap justify-center gap-2">
      {CATEGORY_ORDER.map((c) =>
        chip(c, CATEGORY_INFO[c], counts.get(c)?.unread ?? 0, () => go(c)),
      )}
      {drafts > 0 &&
        chip("drafts", { label: "Bozze", icon: PenLine, tone: "text-drafts" }, drafts, () =>
          useMail.getState().setFolder("all:drafts"),
        )}
    </div>
  );
}
