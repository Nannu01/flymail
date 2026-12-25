import { describe, expect, it } from "vitest";

import { parseRule, ruleText, writeRule } from "./rule";
import {
  addMonths,
  atMinutes,
  DAY,
  daysOf,
  fromFields,
  HOUR,
  layoutBars,
  layoutDay,
  monthWeeks,
  reminderText,
  startOfWeek,
  toFields,
  untilText,
  utcDay,
  weekNumber,
  whenText,
} from "./time";

const day = (y: number, m: number, d: number) => new Date(y, m - 1, d);
const event = (start: number, end: number, allDay = false) => ({ start, end, allDay });

describe("days", () => {
  it("builds weeks and months from any first day", () => {
    expect(startOfWeek(day(2026, 12, 27), 1)).toEqual(day(2026, 12, 21));
    expect(startOfWeek(day(2026, 12, 27), 0)).toEqual(day(2026, 12, 27));
    const weeks = monthWeeks(day(2026, 2, 10), 1);
    expect(weeks[0]![0]).toEqual(day(2026, 1, 26));
    expect(weeks.at(-1)!.at(-1)).toEqual(day(2026, 3, 1));
    expect(addMonths(day(2026, 1, 31), 1)).toEqual(day(2026, 2, 28));
    expect(weekNumber(day(2027, 1, 1))).toBe(53);
    expect(weekNumber(day(2026, 1, 1))).toBe(1);
  });

  it("knows the days an event touches", () => {
    const d = day(2026, 3, 2);
    expect(daysOf(event(utcDay(d), utcDay(d) + 2 * DAY, true))).toEqual([d, day(2026, 3, 3)]);
    // Until midnight: not the day after.
    expect(daysOf(event(atMinutes(d, 1200), day(2026, 3, 3).getTime()))).toEqual([d, d]);
  });

  it("puts overlapping events side by side", () => {
    const d = day(2026, 3, 2);
    const at = (a: number, b: number) => event(atMinutes(d, a * 60), atMinutes(d, b * 60));
    const placed = layoutDay([at(9, 11), at(10, 12), at(11, 13), at(15, 16)], d);
    expect(placed.map((p) => [p.column, p.columns])).toEqual([
      [0, 2],
      [1, 2],
      [0, 2],
      [0, 1],
    ]);
  });

  it("puts long events on lanes", () => {
    const days = Array.from({ length: 7 }, (_, i) => day(2026, 3, 2 + i));
    const long = (a: number, b: number) =>
      event(utcDay(day(2026, 3, a)), utcDay(day(2026, 3, b)) + DAY, true);
    const bars = layoutBars([long(1, 3), long(3, 5), long(5, 20)], days);
    expect(bars.map((b) => [b.from, b.to, b.lane])).toEqual([
      [0, 1, 0],
      [1, 3, 1],
      [3, 6, 0],
    ]);
  });

  it("reads and writes times in other time zones", () => {
    const at = Date.UTC(2026, 2, 2, 15, 30);
    expect(toFields(at, "America/New_York")).toEqual({ date: "2026-03-02", time: "10:30" });
    expect(fromFields("2026-03-02", "10:30", "America/New_York")).toBe(at);
    // The night the clocks change.
    expect(fromFields("2026-03-29", "03:00", "Europe/Rome")).toBe(Date.UTC(2026, 2, 29, 1));
    expect(fromFields("2026-03", "10:30", "Europe/Rome")).toBeNull();
  });

  it("says when", () => {
    const now = new Date(2026, 2, 2, 9, 0);
    const start = atMinutes(day(2026, 3, 2), 600);
    expect(whenText(event(start, start + HOUR), now)).toBe("Oggi, 10:00–11:00");
    expect(untilText(start, start + HOUR, now.getTime())).toBe("Tra 1 h");
    expect(reminderText(120)).toBe("2 ore prima");
    expect(reminderText(90)).toBe("90 minuti prima");
  });
});

describe("rules", () => {
  const start = atMinutes(day(2026, 3, 2), 600);

  it("goes back and forth", () => {
    for (const line of [
      "RRULE:FREQ=DAILY",
      "RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TH;COUNT=8",
      "RRULE:FREQ=MONTHLY",
    ]) {
      const rule = parseRule([line]);
      expect(rule).not.toBe("other");
      expect(writeRule(rule as never, false)).toEqual([line]);
    }
    const until = writeRule(
      { freq: "DAILY", interval: 1, days: [], end: { kind: "until", day: day(2026, 6, 30) } },
      false,
      ["RRULE:FREQ=DAILY", "EXDATE:20260303T090000Z"],
    );
    expect(until[1]).toBe("EXDATE:20260303T090000Z");
    const back = parseRule(until);
    expect(back !== "other" && back?.end).toEqual({ kind: "until", day: day(2026, 6, 30) });
  });

  it("leaves alone what it does not understand", () => {
    expect(parseRule(["RRULE:FREQ=MONTHLY;BYDAY=2TU"])).toBe("other");
    expect(parseRule([])).toBeNull();
  });

  it("speaks", () => {
    const text = (l: string) => ruleText([l], start, false);
    expect(text("RRULE:FREQ=WEEKLY")).toBe("Ogni settimana di lunedì");
    expect(text("RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR")).toBe("Ogni giorno feriale");
    expect(text("RRULE:FREQ=YEARLY;COUNT=3")).toBe("Ogni anno il 2 marzo, 3 volte");
  });
});
