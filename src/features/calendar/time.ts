/** Days, weeks and time zones for the calendar. Days are local midnights. */
import type { Occurrence_Serialize } from "@/lib/bindings";

export const MINUTE = 60_000;
export const HOUR = 60 * MINUTE;
export const DAY = 24 * HOUR;

export const LOCAL_ZONE = Intl.DateTimeFormat().resolvedOptions().timeZone || "Europe/Rome";

export function startOfDay(at: Date | number): Date {
  const d = new Date(at);
  d.setHours(0, 0, 0, 0);
  return d;
}

/** Calendar days, not 24 hours: right across daylight saving changes too. */
export function addDays(day: Date, n: number): Date {
  return new Date(
    day.getFullYear(),
    day.getMonth(),
    day.getDate() + n,
    day.getHours(),
    day.getMinutes(),
  );
}

/** The same day of another month, or its last one. */
export function addMonths(day: Date, n: number): Date {
  const last = new Date(day.getFullYear(), day.getMonth() + n + 1, 0).getDate();
  return new Date(day.getFullYear(), day.getMonth() + n, Math.min(day.getDate(), last));
}

export function sameDay(a: Date | number, b: Date | number): boolean {
  return startOfDay(a).getTime() === startOfDay(b).getTime();
}

/** Days from `a` to `b`. */
export function daysBetween(a: Date, b: Date): number {
  return Math.round((utcDay(b) - utcDay(a)) / DAY);
}

/** `weekStart`: 0 is Sunday, 1 Monday, 6 Saturday. */
export function startOfWeek(day: Date | number, weekStart: number): Date {
  const d = startOfDay(day);
  return addDays(d, -((d.getDay() - weekStart + 7) % 7));
}

/** The weeks that show a whole month. */
export function monthWeeks(day: Date, weekStart: number): Date[][] {
  const first = startOfWeek(new Date(day.getFullYear(), day.getMonth(), 1), weekStart);
  const last = new Date(day.getFullYear(), day.getMonth() + 1, 0);
  const weeks: Date[][] = [];
  for (let w = first; w <= last; w = addDays(w, 7))
    weeks.push(Array.from({ length: 7 }, (_, i) => addDays(w, i)));
  return weeks;
}

/** ISO 8601: the week of the year's first Thursday is number 1. */
export function weekNumber(day: Date): number {
  const thursday = addDays(startOfWeek(day, 1), 3);
  const first = addDays(startOfWeek(new Date(thursday.getFullYear(), 0, 4), 1), 3);
  return 1 + Math.round(daysBetween(first, thursday) / 7);
}

/** All-day events are dates: midnight UTC, whatever the time zone. */
export function utcDay(day: Date): number {
  return Date.UTC(day.getFullYear(), day.getMonth(), day.getDate());
}
export function fromUtcDay(ms: number): Date {
  const d = new Date(ms);
  return new Date(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate());
}

export type Span = Pick<Occurrence_Serialize, "start" | "end" | "allDay">;

/** The first and the last day an event touches. */
export function daysOf(e: Span): [Date, Date] {
  if (e.allDay) {
    const last = Math.max(e.start, e.end - DAY);
    return [fromUtcDay(e.start), fromUtcDay(last)];
  }
  // One that ends at midnight does not touch the next day.
  return [startOfDay(e.start), startOfDay(Math.max(e.start, e.end - 1))];
}

/** Shown in the strip on top instead of among the hours. */
export function isLong(e: Span): boolean {
  return e.allDay || e.end - e.start >= DAY;
}

export function touches(e: Span, day: Date): boolean {
  const [first, last] = daysOf(e);
  return first <= day && day <= last;
}

/** Minutes from midnight as the clock says. */
export function minutesOf(at: number | Date): number {
  const d = new Date(at);
  return d.getHours() * 60 + d.getMinutes();
}

/** A moment of a day given in minutes from midnight, as the clock says; days before and after too. */
export function atMinutes(day: Date, minutes: number): number {
  return new Date(day.getFullYear(), day.getMonth(), day.getDate(), 0, minutes).getTime();
}

export type Placed<T> = {
  event: T;
  /** Minutes from midnight. */
  top: number;
  height: number;
  column: number;
  columns: number;
};

/** Places the events of one day side by side where they overlap. */
export function layoutDay<T extends Span>(events: T[], day: Date, shortest = 20): Placed<T>[] {
  const next = addDays(day, 1).getTime();
  const rows = events
    .map((event) => {
      const top = event.start <= day.getTime() ? 0 : minutesOf(event.start);
      const end = event.end >= next ? 1440 : minutesOf(event.end);
      return { event, top, end: Math.max(end, top + shortest) };
    })
    .sort((a, b) => a.top - b.top || b.end - a.end);
  const out: Placed<T>[] = [];
  let group: Placed<T>[] = [];
  let free: number[] = [];
  let until = -1;
  const close = () => {
    for (const p of group) p.columns = free.length;
    out.push(...group);
    [group, free] = [[], []];
  };
  for (const { event, top, end } of rows) {
    if (top >= until) close();
    let column = free.findIndex((f) => f <= top);
    if (column < 0) column = free.length;
    free[column] = end;
    until = Math.max(until, end);
    group.push({ event, top, height: end - top, column, columns: 1 });
  }
  close();
  return out;
}

export type Bar<T> = { event: T; lane: number; from: number; to: number };

/** Places events that last days on the lanes of a row of days. `from` and `to` are columns. */
export function layoutBars<T extends Span>(events: T[], days: Date[]): Bar<T>[] {
  const lanes: number[] = [];
  return events
    .map((event) => {
      const [first, last] = daysOf(event);
      const from = Math.max(0, daysBetween(days[0]!, first));
      const to = Math.min(days.length - 1, daysBetween(days[0]!, last));
      return { event, from, to };
    })
    .filter((b) => b.from <= b.to)
    .sort(
      (a, b) =>
        a.from - b.from ||
        b.to - a.to ||
        Number(isLong(b.event)) - Number(isLong(a.event)) ||
        a.event.start - b.event.start,
    )
    .map((b) => {
      let lane = lanes.findIndex((end) => end < b.from);
      if (lane < 0) lane = lanes.length;
      lanes[lane] = b.to;
      return { ...b, lane };
    });
}

// ---------------------------------------------------------------------------------------------
// Dates and times as form fields, in any time zone

const pad = (n: number, len = 2) => String(n).padStart(len, "0");

/** `YYYY-MM-DD` of a local day. */
export function dateField(d: Date): string {
  return `${pad(d.getFullYear(), 4)}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** The local day of `YYYY-MM-DD`, or `null` while it is being typed. */
export function parseDateField(s: string): Date | null {
  const m = /^(\d{4})-(\d\d)-(\d\d)$/.exec(s);
  if (!m || Number(m[1]) < 1900) return null;
  return new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
}

function wall(ms: number, zone: string): number[] {
  const parts = new Intl.DateTimeFormat("en-US", {
    timeZone: zone,
    hourCycle: "h23",
    year: "numeric",
    month: "numeric",
    day: "numeric",
    hour: "numeric",
    minute: "numeric",
  }).formatToParts(ms);
  return ["year", "month", "day", "hour", "minute"].map((t) =>
    Number(parts.find((p) => p.type === t)?.value ?? 0),
  );
}

export function knownZone(zone: string | null): string {
  try {
    if (zone) new Intl.DateTimeFormat("en-US", { timeZone: zone });
    return zone ?? LOCAL_ZONE;
  } catch {
    return LOCAL_ZONE;
  }
}

/** Date and time (`HH:MM`) of a moment in a time zone. */
export function toFields(ms: number, zone: string): { date: string; time: string } {
  const [y, mo, d, h, mi] = wall(ms, zone) as [number, number, number, number, number];
  return { date: `${pad(y, 4)}-${pad(mo)}-${pad(d)}`, time: `${pad(h)}:${pad(mi)}` };
}

/** The moment of a date and time in a time zone; `null` if they are not complete. */
export function fromFields(date: string, time: string, zone: string): number | null {
  const day = parseDateField(date);
  const t = /^(\d\d):(\d\d)/.exec(time);
  if (!day || !t) return null;
  const wanted = utcDay(day) + (Number(t[1]) * 60 + Number(t[2])) * MINUTE;
  let at = wanted;
  // The offset at the first guess may not be the one at the moment itself.
  for (let i = 0; i < 2; i++) {
    const [y, mo, d, h, mi] = wall(at, zone) as [number, number, number, number, number];
    at += wanted - Date.UTC(y, mo - 1, d, h, mi);
  }
  return at;
}

// ---------------------------------------------------------------------------------------------
// Words

const fmt = (o: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat("it-IT", o);
const TIME = fmt({ hour: "2-digit", minute: "2-digit" });
const LONG_DAY = fmt({ weekday: "long", day: "numeric", month: "long" });
const SHORT_DAY = fmt({ weekday: "short", day: "numeric", month: "short" });
const LONG_DAY_YEAR = fmt({ weekday: "long", day: "numeric", month: "long", year: "numeric" });
const MONTH = fmt({ month: "long", year: "numeric" });
const MONTH_ONLY = fmt({ month: "long" });
const MONTH_SHORT = fmt({ month: "short" });

export const capital = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
export const timeText = (at: number | Date) => TIME.format(at);
export const monthName = (d: Date) => capital(MONTH.format(d));

export function dayText(d: Date, now = new Date()): string {
  const days = daysBetween(startOfDay(now), d);
  if (days === 0) return "Oggi";
  if (days === 1) return "Domani";
  if (days === -1) return "Ieri";
  return capital((d.getFullYear() === now.getFullYear() ? LONG_DAY : LONG_DAY_YEAR).format(d));
}

/** Title of the calendar for the days it shows. */
export function rangeText(first: Date, last: Date): string {
  if (first.getMonth() === last.getMonth()) return monthName(first);
  const sameYear = first.getFullYear() === last.getFullYear();
  const start = capital(MONTH_SHORT.format(first)) + (sameYear ? "" : ` ${first.getFullYear()}`);
  return `${start} – ${capital(MONTH_SHORT.format(last))} ${last.getFullYear()}`;
}
export const monthOnly = (d: Date) => capital(MONTH_ONLY.format(d));

/** "Alle 10:00", but "all'01:00". */
const withTime = (before: string, elided: string, at: number) =>
  `${new Date(at).getHours() === 1 ? elided : `${before} `}${timeText(at)}`;
const fromTime = (at: number) => withTime("Dalle", "Dall'", at);
const untilTime = (at: number) => withTime("Fino alle", "Fino all'", at);

/** Whether an event with its hours goes past a midnight. */
export function crossesDays(e: Span): boolean {
  const [first, last] = daysOf(e);
  return !e.allDay && first < last;
}

/**
 * The hours of an event as seen from one of its days: where it goes on, only when it ends. The
 * start belongs to the day it starts.
 */
export function dayTimeText(e: Span, day: Date): string {
  if (e.allDay) return "Tutto il giorno";
  const [first, last] = daysOf(e);
  if (day <= first)
    return !(first < last) || e.end - e.start < DAY / 2
      ? `${timeText(e.start)}–${timeText(e.end)}`
      : fromTime(e.start);
  // In the middle, or until the very end of the day.
  if (day < last || e.end >= addDays(last, 1).getTime()) return "Tutto il giorno";
  return untilTime(e.end);
}

/** The hours at the two ends of an event drawn over some days, if those days show them. */
export function edgeTimes(e: Span, from: Date, to: Date): { start: string; end: string } {
  if (!crossesDays(e)) return { start: "", end: "" };
  const [first, last] = daysOf(e);
  const start = first >= from ? timeText(e.start) : "";
  if (last > to || (!start && e.end >= addDays(last, 1).getTime())) return { start, end: "" };
  return { start, end: start ? timeText(e.end) : untilTime(e.end).toLowerCase() };
}

/** When something else takes place, next to an event on the days of `when`. */
export function conflictTime(e: Span, when: Span): string {
  if (e.allDay) return "tutto il giorno";
  const day = daysOf(when)[0];
  // It may have started days before: then what matters is when it ends.
  return e.start < day.getTime() ? dayTimeText(e, day).toLowerCase() : timeText(e.start);
}

/** What the day has next: not a trip that has been going on since yesterday. */
export function nextUp<T extends Span & { status: string }>(
  events: T[],
  now: number,
): T | undefined {
  const timed = events.filter((e) => !e.allDay && e.status !== "cancelled" && e.end > now);
  return timed.find((e) => e.start > now || !crossesDays(e)) ?? timed[0];
}

/** The video call to join now: the one that starts last among those begun or about to. */
export function callNow<T extends Span & { status: string; conferenceUrl: string | null }>(
  events: T[],
  now: number,
): T | undefined {
  return events.findLast(
    (e) =>
      e.conferenceUrl &&
      !e.allDay &&
      e.status !== "cancelled" &&
      e.end > now &&
      e.start - now < 15 * MINUTE,
  );
}

/** When an event takes place, in full. */
export function whenText(e: Span, now = new Date()): string {
  const [first, last] = daysOf(e);
  if (e.allDay) {
    if (sameDay(first, last)) return `${dayText(first, now)}, tutto il giorno`;
    return `${capital(SHORT_DAY.format(first))} – ${SHORT_DAY.format(last)}`;
  }
  if (sameDay(first, last) || e.end - e.start < DAY / 2)
    return `${dayText(first, now)}, ${timeText(e.start)}–${timeText(e.end)}`;
  return `${capital(SHORT_DAY.format(e.start))} ${timeText(e.start)} – ${SHORT_DAY.format(e.end)} ${timeText(e.end)}`;
}

/** The same for one of its days: after the first the end comes before, then when it started. */
export function whenTextOn(e: Span, day: Date, now = new Date()): [string, string] {
  if (!crossesDays(e) || day <= daysOf(e)[0]) return [whenText(e, now), ""];
  const until = dayTimeText(e, day).toLowerCase();
  const [first] = daysOf(e);
  return [
    `${dayText(day, now)}, ${until}`,
    `Iniziato ${dayText(first, now).toLowerCase()} ${withTime("alle", "all'", e.start)}`,
  ];
}

/** How long until something starts: "tra 20 min". */
export function untilText(start: number, end: number, now: number): string {
  if (start <= now) return end > now ? "In corso" : "Finito";
  const minutes = Math.ceil((start - now) / MINUTE);
  if (minutes < 60) return `Tra ${minutes} min`;
  const hours = Math.floor(minutes / 60);
  if (hours < 12)
    return minutes % 60 === 0 ? `Tra ${hours} h` : `Tra ${hours} h ${minutes % 60} min`;
  return "";
}

const REMINDER_UNITS: [number, string, string][] = [
  [7 * 1440, "settimana", "settimane"],
  [1440, "giorno", "giorni"],
  [60, "ora", "ore"],
  [1, "minuto", "minuti"],
];

export function reminderText(minutes: number): string {
  if (minutes === 0) return "All'ora dell'evento";
  const [size, one, many] = REMINDER_UNITS.find(([s]) => minutes % s === 0)!;
  const n = minutes / size;
  return `${n} ${n === 1 ? one : many} prima`;
}
