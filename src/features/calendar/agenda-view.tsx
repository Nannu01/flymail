/** The coming events as a list. */
import { CalendarCheck, MapPin, Video } from "lucide-react";
import { useMemo } from "react";

import { cn } from "@/lib/utils";

import type { Calendar, Occurrence } from "./data";
import { EventPopover } from "./event-popover";
import { keyOfEvent, useCalendar } from "./store";
import { AGENDA_DAYS } from "./navigate";
import { addDays, capital, daysBetween, sameDay, timeText, touches } from "./time";

const WEEKDAY = new Intl.DateTimeFormat("it-IT", { weekday: "long" });
const MONTH = new Intl.DateTimeFormat("it-IT", { month: "short" });

export function AgendaView({
  day,
  events,
  calendars,
  now,
}: {
  day: Date;
  events: Occurrence[];
  calendars: Map<number, Calendar>;
  now: number;
}) {
  const groups = useMemo(
    () =>
      Array.from({ length: AGENDA_DAYS }, (_, i) => addDays(day, i))
        .map((d) => ({
          day: d,
          events: events
            .filter((e) => touches(e, d))
            .sort((a, b) => Number(b.allDay) - Number(a.allDay) || a.start - b.start),
        }))
        .filter((g) => g.events.length > 0),
    [day, events],
  );
  if (groups.length === 0)
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-2 text-muted-foreground">
        <CalendarCheck className="size-9" strokeWidth={1.2} />
        <p className="text-sm">Nessun impegno nei prossimi due mesi.</p>
      </div>
    );
  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-5 pb-6">
      {groups.map((g) => (
        <section key={g.day.getTime()} className="flex gap-4 border-b py-3 last:border-b-0">
          <h2 className="flex w-28 shrink-0 items-baseline gap-2">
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
              <br />
              {daysBetween(new Date(now), g.day) === 0 ? "Oggi" : WEEKDAY.format(g.day)}
            </span>
          </h2>
          <ul className="flex min-w-0 flex-1 flex-col gap-0.5">
            {g.events.map((e) => (
              <li key={keyOfEvent(e)}>
                <AgendaRow
                  event={e}
                  calendar={calendars.get(e.calendarId)}
                  id={`${keyOfEvent(e)}@${g.day.getTime()}`}
                  past={!e.allDay && e.end < now}
                />
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

export function AgendaRow({
  event: e,
  calendar,
  id,
  past = false,
  trailing,
}: {
  event: Occurrence;
  calendar: Calendar | undefined;
  id: string;
  past?: boolean;
  trailing?: React.ReactNode;
}) {
  return (
    <EventPopover event={e} calendar={calendar} id={id} side="bottom">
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
          className="h-8 w-1 shrink-0 rounded-full"
          style={{
            background:
              e.myAnswer === "needsAction"
                ? `repeating-linear-gradient(${calendar?.color} 0 4px, transparent 4px 7px)`
                : calendar?.color,
          }}
        />
        <span className="w-24 shrink-0 text-xs text-muted-foreground tabular">
          {e.allDay ? "Tutto il giorno" : `${timeText(e.start)}–${timeText(e.end)}`}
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
