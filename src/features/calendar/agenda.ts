/** The days of the agenda, from the events of a long stretch of time. */
import { addDays, daysOf, startOfDay, type Span } from "./time";

/** Days asked to the backend at a time. */
export const CHUNK_DAYS = 60;

export type AgendaDay<T> = { day: Date; events: T[] };

/** The days with events, plus today and the chosen day, in order. */
export function agendaDays<T extends Span & { id: number; at: number | null }>(
  events: T[],
  chosen: Date,
  now: number,
): AgendaDay<T>[] {
  const days = new Map<number, AgendaDay<T>>();
  const at = (day: Date) => {
    const key = day.getTime();
    let found = days.get(key);
    if (!found) days.set(key, (found = { day, events: [] }));
    return found;
  };
  at(startOfDay(chosen));
  at(startOfDay(now));
  // Two stretches of time overlap by a day: the events there come twice.
  const seen = new Set<string>();
  for (const e of events) {
    const key = `${e.id}:${e.at ?? ""}:${e.start}`;
    if (seen.has(key)) continue;
    seen.add(key);
    const [first, last] = daysOf(e);
    for (let d = first; d <= last; d = addDays(d, 1)) at(d).events.push(e);
  }
  for (const d of days.values())
    d.events.sort((a, b) => Number(b.allDay) - Number(a.allDay) || a.start - b.start);
  return [...days.values()].sort((a, b) => a.day.getTime() - b.day.getTime());
}
