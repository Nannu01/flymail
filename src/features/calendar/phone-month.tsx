/** The month on a phone: days with dots, and below what the chosen one holds
 * (docs/UI_SPEC.md §19). */
import { Plus } from "lucide-react";
import { useMemo } from "react";

import { Button } from "@/components/ui/button";
import { useSettings } from "@/lib/settings";

import { AgendaRow } from "./agenda-view";
import type { Calendar, Occurrence } from "./data";
import { newEventAt } from "./navigate";
import { DayDots, DayNumber } from "./phone-strip";
import { useSideways } from "./sideways";
import { keyOfEvent, useCalendar } from "./store";
import {
  addDays,
  capital,
  dayText,
  isLong,
  monthWeeks,
  sameDay,
  touches,
  weekNumber,
} from "./time";

const LETTER = new Intl.DateTimeFormat("it-IT", { weekday: "short" });

export function PhoneMonth({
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
  const prefs = useSettings().calendar;
  const { weekStart, weekends, weekNumbers } = prefs;
  const setDay = useCalendar((s) => s.setDay);
  const step = useCalendar((s) => s.step);
  const startNew = useCalendar((s) => s.startNew);
  const weeks = useMemo(
    () =>
      monthWeeks(day, weekStart).map((w) =>
        weekends ? w : w.filter((d) => d.getDay() !== 0 && d.getDay() !== 6),
      ),
    [day, weekStart, weekends],
  );
  const here = useMemo(
    () =>
      events
        .filter((e) => touches(e, day))
        .sort((a, b) => Number(isLong(b)) - Number(isLong(a)) || a.start - b.start),
    [events, day],
  );
  const months = useSideways((by) => step("month", by));
  const days = useSideways((by) => setDay(addDays(day, by)));
  const writable = [...calendars.values()].some((c) => !c.readOnly);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="shrink-0 border-b px-1 pb-1" {...months}>
        <div className="flex">
          {weekNumbers && <span className="w-7 shrink-0" />}
          {weeks[0]!.map((d) => (
            <span
              key={d.getDay()}
              className="flex-1 pb-1 text-center text-2xs text-muted-foreground capitalize"
            >
              {LETTER.format(d)}
            </span>
          ))}
        </div>
        {weeks.map((week) => (
          <div key={week[0]!.getTime()} className="flex items-center">
            {weekNumbers && (
              <span className="w-7 shrink-0 text-center text-2xs text-muted-foreground tabular">
                {weekNumber(week[0]!)}
              </span>
            )}
            {week.map((d) => (
              <button
                key={d.getTime()}
                type="button"
                aria-label={dayText(d)}
                aria-current={sameDay(d, day) ? "date" : undefined}
                onClick={() => setDay(d)}
                className="flex min-w-0 flex-1 flex-col items-center gap-0.5 py-1"
              >
                <DayNumber
                  day={d}
                  chosen={sameDay(d, day)}
                  now={now}
                  faint={d.getMonth() !== day.getMonth()}
                />
                <DayDots day={d} events={events} calendars={calendars} />
              </button>
            ))}
          </div>
        ))}
      </div>
      <div
        key={day.getTime()}
        className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-3 pt-3 pb-24"
        {...days}
      >
        <h2 className="px-2 pb-1.5 text-sm font-semibold">{capital(dayText(day))}</h2>
        {here.length === 0 ? (
          <div className="flex flex-col items-start gap-3 px-2 pt-1 text-sm text-muted-foreground">
            Niente in programma.
            {writable && (
              <Button variant="outline" size="sm" onClick={() => startNew(newEventAt(day, prefs))}>
                <Plus /> Aggiungi un evento
              </Button>
            )}
          </div>
        ) : (
          <ul className="flex flex-col gap-0.5">
            {here.map((e) => (
              <li key={`${keyOfEvent(e)}:${e.start}`}>
                <AgendaRow
                  event={e}
                  day={day}
                  calendar={calendars.get(e.calendarId)}
                  id={`${keyOfEvent(e)}@${day.getTime()}`}
                  past={!e.allDay && e.end < now}
                />
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}
