/** What each view shows, and where "next" and "new event" lead. */
import type { CalendarView } from "@/lib/bindings";
import type { CalendarPrefs } from "@/lib/settings-model";

import {
  addDays,
  addMonths,
  atMinutes,
  HOUR,
  MINUTE,
  monthWeeks,
  sameDay,
  startOfWeek,
} from "./time";

export const AGENDA_DAYS = 60;

type Prefs = Pick<CalendarPrefs, "weekStart" | "weekends" | "dayStart" | "duration">;

/** The days on screen, in order. */
export function periodOf(view: CalendarView, day: Date, prefs: Prefs): Date[] {
  switch (view) {
    case "day":
      return [day];
    case "week": {
      const first = startOfWeek(day, prefs.weekStart);
      const days = Array.from({ length: 7 }, (_, i) => addDays(first, i));
      return prefs.weekends ? days : days.filter((d) => d.getDay() !== 0 && d.getDay() !== 6);
    }
    case "month":
      return monthWeeks(day, prefs.weekStart).flat();
    case "agenda":
      return [day, addDays(day, AGENDA_DAYS - 1)];
  }
}

export function stepOf(view: CalendarView, day: Date, direction: 1 | -1): Date {
  if (view === "day") return addDays(day, direction);
  if (view === "week") return addDays(day, 7 * direction);
  if (view === "month") return addMonths(day, direction);
  return addDays(day, 30 * direction);
}

/** A new event on a day: the next full hour if it is today, or the start of the working day. */
export function newEventAt(day: Date, prefs: Prefs, now = Date.now()) {
  const start = sameDay(day, now)
    ? Math.ceil((now + MINUTE) / HOUR) * HOUR
    : atMinutes(day, (prefs.dayStart + 1) * 60);
  return { start, end: start + prefs.duration * MINUTE, allDay: false };
}
