/** Every event as one list that scrolls on in both directions (docs/UI_SPEC.md §10). */
import { MapPin, Video } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import { isPhone } from "@/lib/platform";
import { cn } from "@/lib/utils";

import { agendaDays, CHUNK_DAYS } from "./agenda";
import { useEventChunks, type Calendar, type Occurrence } from "./data";
import { EventPopover } from "./event-popover";
import { keyOfEvent, useCalendar } from "./store";
import { addDays, capital, dayTimeText, monthName, sameDay } from "./time";

const WEEKDAY = new Intl.DateTimeFormat("it-IT", { weekday: "long" });
const SHORT_WEEKDAY = new Intl.DateTimeFormat("it-IT", { weekday: "short" });
const MONTH = new Intl.DateTimeFormat("it-IT", { month: "short" });
/** How close to an edge (pixels) before the next stretch is asked for. */
const NEAR = 900;
/** Empty stretches in a row before asking the user whether to go on. */
const EMPTY = 4;

/** Mounted again when the user goes to another day (see `key` in `calendar-view.tsx`). */
export function AgendaView({
  day,
  calendars,
  now,
}: {
  day: Date;
  calendars: Map<number, Calendar>;
  now: number;
}) {
  // Stretches of days around the chosen one: -1 is the one just before it.
  const [range, setRange] = useState({ from: -1, to: 0 });
  const { chunks, loading } = useEventChunks(day, range.from, range.to);
  const groups = useMemo(() => agendaDays(chunks.flat(), day, now), [chunks, day, now]);

  const scroll = useRef<HTMLDivElement>(null);
  /** The day at the top, and where: what is added above must not move it. */
  const anchor = useRef({ day: day.getTime(), top: 0 });
  const showDay = useCalendar((s) => s.showAgendaDay);

  const sections = () => [
    ...(scroll.current?.querySelectorAll<HTMLElement>("[data-agenda-day]") ?? []),
  ];
  useLayoutEffect(() => {
    const el = scroll.current;
    if (!el) return;
    const at = sections().find((s) => Number(s.dataset.agendaDay) >= anchor.current.day);
    if (at) el.scrollTop = at.offsetTop - anchor.current.top;
  }, [groups]);

  const onScroll = useCallback(() => {
    const el = scroll.current;
    if (!el) return;
    const at = sections().find((s) => s.offsetTop + s.offsetHeight > el.scrollTop);
    if (!at) return;
    const shown = Number(at.dataset.agendaDay);
    anchor.current = { day: shown, top: at.offsetTop - el.scrollTop };
    showDay(new Date(shown));
  }, [showDay]);

  const emptyAt = (end: "from" | "to") => {
    const edge = end === "from" ? chunks.slice(0, EMPTY) : chunks.slice(-EMPTY);
    return edge.length === EMPTY && edge.every((c) => c.length === 0);
  };
  const [stopBefore, stopAfter] = [emptyAt("from"), emptyAt("to")];
  const more = useCallback(
    (end: "from" | "to", by = 1) =>
      setRange((r) => (end === "from" ? { ...r, from: r.from - by } : { ...r, to: r.to + by })),
    [],
  );
  // Asks for more before the edge comes into view.
  const fill = useCallback(() => {
    const el = scroll.current;
    if (!el || loading) return;
    if (!stopAfter && el.scrollHeight - el.scrollTop - el.clientHeight < NEAR) more("to");
    else if (!stopBefore && el.scrollTop < NEAR) more("from");
  }, [loading, stopAfter, stopBefore, more]);
  useEffect(fill, [fill, groups]);

  const first = addDays(day, range.from * CHUNK_DAYS);
  const last = addDays(day, (range.to + 1) * CHUNK_DAYS - 1);
  return (
    <div
      ref={scroll}
      data-agenda
      tabIndex={-1}
      onScroll={() => {
        onScroll();
        fill();
      }}
      className="relative min-h-0 flex-1 overflow-y-auto overscroll-contain px-5 pb-6 outline-none [overflow-anchor:none]"
    >
      <Edge stopped={stopBefore} onMore={() => more("from", EMPTY)}>
        Nessun impegno da {monthName(first).toLowerCase()}
      </Edge>
      {groups.map((g) => (
        <section
          key={g.day.getTime()}
          data-agenda-day={g.day.getTime()}
          className="flex gap-4 border-b py-3 phone:gap-1"
        >
          <h2 className="flex w-28 shrink-0 items-baseline gap-2 phone:w-14 phone:flex-col phone:gap-0">
            <span
              className={cn(
                "font-display text-2xl leading-8 font-semibold tabular",
                sameDay(g.day, now) && "text-primary",
              )}
            >
              {g.day.getDate()}
            </span>
            <span className="text-xs text-muted-foreground">
              {capital(MONTH.format(g.day))}
              {g.day.getFullYear() !== new Date(now).getFullYear() && ` ${g.day.getFullYear()}`}
              <br />
              {sameDay(g.day, now) ? "Oggi" : (isPhone ? SHORT_WEEKDAY : WEEKDAY).format(g.day)}
            </span>
          </h2>
          {g.events.length === 0 ? (
            <p className="self-center px-2 text-sm text-muted-foreground">Niente in programma.</p>
          ) : (
            <ul className="flex min-w-0 flex-1 flex-col gap-0.5">
              {g.events.map((e) => (
                <li key={`${keyOfEvent(e)}:${e.start}`}>
                  <AgendaRow
                    event={e}
                    day={g.day}
                    calendar={calendars.get(e.calendarId)}
                    id={`${keyOfEvent(e)}@${g.day.getTime()}`}
                    past={!e.allDay && e.end < now}
                  />
                </li>
              ))}
            </ul>
          )}
        </section>
      ))}
      <Edge stopped={stopAfter} onMore={() => more("to", EMPTY)}>
        Nessun altro impegno fino a {monthName(last).toLowerCase()}
      </Edge>
    </div>
  );
}

function Edge({
  stopped,
  onMore,
  children,
}: {
  stopped: boolean;
  onMore: () => void;
  children: React.ReactNode;
}) {
  if (!stopped) return <div className="h-6" />;
  return (
    <div className="flex items-center justify-center gap-2 py-4 text-xs text-muted-foreground">
      {children}
      <Button variant="ghost" size="xs" onClick={onMore}>
        Guarda oltre
      </Button>
    </div>
  );
}

/** An event in the list of one of its days. */
export function AgendaRow({
  event: e,
  day,
  calendar,
  id,
  past = false,
  trailing,
}: {
  event: Occurrence;
  day: Date;
  calendar: Calendar | undefined;
  id: string;
  past?: boolean;
  trailing?: React.ReactNode;
}) {
  const when = dayTimeText(e, day);
  return (
    <EventPopover event={e} day={day} calendar={calendar} id={id} side="bottom">
      <button
        type="button"
        data-event
        onClick={() => useCalendar.getState().setOpen(id)}
        onDoubleClick={() =>
          e.editable && useCalendar.getState().edit({ kind: "event", id: e.id, at: e.at })
        }
        className={cn(
          "flex w-full items-center gap-3 rounded-lg px-2 py-1.5 text-left hover:bg-hover",
          past && "opacity-60",
        )}
      >
        <span
          aria-hidden
          className="h-8 w-1 shrink-0 rounded-full phone:h-auto phone:self-stretch"
          style={{
            background:
              e.myAnswer === "needsAction"
                ? `repeating-linear-gradient(${calendar?.color} 0 4px, transparent 4px 7px)`
                : calendar?.color,
          }}
        />
        <span className="w-24 shrink-0 text-xs text-muted-foreground tabular phone:hidden">
          {when}
        </span>
        <span className="min-w-0 flex-1">
          <span
            className={cn(
              "block truncate text-sm font-medium",
              e.myAnswer === "declined" && "line-through",
            )}
          >
            {e.summary || "Senza titolo"}
          </span>
          {isPhone && <span className="block text-xs text-muted-foreground tabular">{when}</span>}
          {e.location && (
            <span className="flex items-center gap-1 truncate text-xs text-muted-foreground">
              <MapPin className="size-3 shrink-0" /> {e.location}
            </span>
          )}
        </span>
        {e.conferenceUrl && <Video className="size-4 shrink-0 text-muted-foreground" />}
        {trailing}
      </button>
    </EventPopover>
  );
}
