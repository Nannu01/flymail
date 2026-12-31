import { describe, expect, it } from "vitest";

import { agendaDays } from "./agenda";
import { copyOf } from "./fields";
import { shiftDay, stepOf } from "./navigate";
import { parseRule, ruleText, writeRule } from "./rule";
import { wheelSteps } from "./wheel";
import {
  addMonths,
  atMinutes,
  callNow,
  conflictTime,
  DAY,
  dayTimeText,
  daysOf,
  edgeTimes,
  fromFields,
  HOUR,
  layoutBars,
  layoutDay,
  monthWeeks,
  nextUp,
  reminderText,
  startOfWeek,
  toFields,
  untilText,
  utcDay,
  weekNumber,
  whenText,
  whenTextOn,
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

describe("events past midnight", () => {
  const d = (n: number) => day(2026, 3, n);
  const night = event(atMinutes(d(2), 1380), atMinutes(d(3), 120));
  const trip = event(atMinutes(d(2), 840), atMinutes(d(4), 600));

  it("says the start on the first day and only the end on the last", () => {
    expect([d(2), d(3)].map((x) => dayTimeText(night, x))).toEqual([
      "23:00–02:00",
      "Fino alle 02:00",
    ]);
    expect([d(2), d(3), d(4)].map((x) => dayTimeText(trip, x))).toEqual([
      "Dalle 14:00",
      "Tutto il giorno",
      "Fino alle 10:00",
    ]);
    // Until midnight: one day only, and the last one is whole.
    expect(dayTimeText(event(atMinutes(d(2), 1200), d(3).getTime()), d(2))).toBe("20:00–00:00");
    expect(dayTimeText(event(atMinutes(d(2), 600), d(4).getTime()), d(3))).toBe("Tutto il giorno");
    expect(dayTimeText(event(atMinutes(d(2), 1380), atMinutes(d(3), 75)), d(3))).toBe(
      "Fino all'01:15",
    );
  });

  it("puts each hour at its own end of a bar", () => {
    expect(edgeTimes(night, d(2), d(3))).toEqual({ start: "23:00", end: "02:00" });
    // Cut by the end of a week.
    expect(edgeTimes(night, d(2), d(2))).toEqual({ start: "23:00", end: "" });
    expect(edgeTimes(night, d(3), d(3))).toEqual({ start: "", end: "fino alle 02:00" });
    expect(edgeTimes(trip, d(3), d(3))).toEqual({ start: "", end: "" });
    const plain = event(atMinutes(d(2), 600), atMinutes(d(2), 660));
    expect(edgeTimes(plain, d(2), d(2))).toEqual({ start: "", end: "" });
  });

  it("tells in the details when it started", () => {
    const now = new Date(2026, 2, 3, 0, 30);
    expect(whenTextOn(night, d(3), now)).toEqual([
      "Oggi, fino alle 02:00",
      "Iniziato ieri alle 23:00",
    ]);
    expect(whenTextOn(night, d(2), now)).toEqual(["Ieri, 23:00–02:00", ""]);
  });
});

describe("what is on now", () => {
  const at = (h: number, m = 0, d = 3) => new Date(2026, 2, d, h, m).getTime();
  const make = (start: number, end: number, conferenceUrl: string | null = null) => ({
    ...event(start, end),
    status: "confirmed",
    conferenceUrl,
  });
  const trip = make(at(14, 0, 2), at(10, 0, 5));
  const lesson = make(at(10), at(12));
  const call = make(at(11), at(11, 30), "https://meet/a");
  const late = make(at(11, 25), at(12), "https://meet/b");

  it("does not let a trip of days hide what comes next", () => {
    expect(nextUp([trip, lesson, call], at(9))).toBe(lesson);
    expect(nextUp([trip, lesson, call], at(10, 30))).toBe(lesson);
    expect(nextUp([trip], at(9))).toBe(trip);
    expect(nextUp([{ ...lesson, status: "cancelled" }, call], at(9))).toBe(call);
  });

  it("offers the video call even while something else goes on", () => {
    const all = [trip, lesson, call, late];
    expect(callNow(all, at(10, 40))).toBeUndefined();
    expect(callNow(all, at(10, 50))).toBe(call);
    // Two at once: the one about to begin.
    expect(callNow(all, at(11, 15))).toBe(late);
    expect(callNow(all, at(12, 5))).toBeUndefined();
    expect(callNow([{ ...call, status: "cancelled" }], at(11))).toBeUndefined();
  });

  it("says until when something that started before takes the time of an invitation", () => {
    const invite = event(at(9, 0, 5), at(11, 0, 5));
    expect(conflictTime(trip, invite)).toBe("fino alle 10:00");
    expect(conflictTime(trip, event(at(9), at(10)))).toBe("tutto il giorno");
    expect(conflictTime(lesson, event(at(11), at(12)))).toBe("10:00");
  });
});

describe("a copy of an event", () => {
  const guest = (email: string, answer: string) => ({ email, name: null, answer });
  const fields = {
    summary: "Riunione",
    recurrence: ["RRULE:FREQ=WEEKLY"],
    attendees: [guest("Io@x.it", "accepted"), guest("anna@x.it", "declined")],
  } as unknown as Parameters<typeof copyOf>[0];

  it("happens once and asks everybody again", () => {
    const copy = copyOf(fields, true, "io@x.it");
    expect(copy.recurrence).toEqual([]);
    expect(copy.attendees).toEqual([guest("anna@x.it", "needsAction")]);
    expect(fields.recurrence).toHaveLength(1);
  });

  it("invites nobody if the event is of somebody else", () => {
    expect(copyOf(fields, false, "io@x.it").attendees).toEqual([]);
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

describe("wheel", () => {
  it("goes one step for a notch and one for a swipe with its inertia", () => {
    const notch = wheelSteps();
    expect([notch(100, 0), notch(100, 1000), notch(-100, 2000)]).toEqual([1, 1, -1]);

    const swipe = wheelSteps();
    const deltas = [4, 18, 40, 70, 60, 50, 42, 30, 20, 12, 7, 4, 2, 1, 1];
    const moved = deltas.map((d, i) => swipe(d, i * 60));
    expect(moved.filter(Boolean)).toEqual([1]);
    // A second swipe while the first is still slowing down.
    expect(swipe(55, deltas.length * 60)).toBe(1);
  });

  it("keeps going while a mouse wheel turns", () => {
    const step = wheelSteps();
    const moved = Array.from({ length: 11 }, (_, i) => step(100, i * 100));
    expect(moved.filter(Boolean)).toHaveLength(3);
  });
});

describe("agenda", () => {
  it("groups by day without repeating the events of two stretches", () => {
    const d = day(2026, 3, 2);
    const one = { id: 1, at: null, ...event(atMinutes(d, 600), atMinutes(d, 660)) };
    const long = { id: 2, at: null, ...event(utcDay(d), utcDay(d) + 2 * DAY, true) };
    const days = agendaDays([one, long, one], day(2026, 3, 5), day(2026, 3, 1).getTime());
    expect(days.map((x) => [x.day.getDate(), x.events.map((e) => e.id)])).toEqual([
      [1, []],
      [2, [2, 1]],
      [3, [2]],
      [5, []],
    ]);
  });

  it("goes over the weekend for who hides it", () => {
    const friday = new Date(2027, 0, 1);
    expect(shiftDay(friday, 1, true)).toEqual(new Date(2027, 0, 2));
    expect(shiftDay(friday, 1, false)).toEqual(new Date(2027, 0, 4));
    expect(shiftDay(new Date(2027, 0, 4), -3, false)).toEqual(new Date(2026, 11, 30));
    expect(shiftDay(friday, 0, false)).toEqual(friday);
  });
  it("steps by month from the day on top", () => {
    expect(stepOf("agenda", day(2026, 1, 31), 1)).toEqual(day(2026, 2, 1));
    expect(stepOf("month", day(2026, 1, 31), 1)).toEqual(day(2026, 2, 28));
  });
});
