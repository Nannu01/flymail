/** In-memory calendars for the browser preview and the unit tests; same shapes as Rust's. */
import type {
  Answer,
  Calendar_Serialize,
  EventDetail_Serialize,
  EventFields_Serialize,
  Invite_Serialize,
  Occurrence_Serialize,
  Scope,
} from "@/lib/bindings";

import { emptyFields } from "./fields";
import { parseRule, WEEKDAYS, writeRule } from "./rule";
import { addDays, addMonths, atMinutes, DAY, MINUTE, startOfDay, utcDay } from "./time";

type Stored = {
  id: number;
  calendarId: number;
  fields: EventFields_Serialize;
  organizer: { name: string | null; email: string } | null;
  myAnswer: Answer | null;
  /** Occurrences taken away from the series. */
  skip: number[];
};

const calendars: Calendar_Serialize[] = [
  [1, 1, "Personale", null, true, false],
  [2, 1, "Famiglia", "#33a06f", false, false],
  [3, 1, "Festività in Italia", "#8e8e93", false, true],
  [4, 2, "Lezioni", null, true, false],
  [5, 3, "Casa", "#e0703a", true, false],
].map(([id, accountId, name, color, primary, readOnly]) => ({
  id: id as number,
  accountId: accountId as number,
  name: name as string,
  color: color as string | null,
  primary: primary as boolean,
  readOnly: readOnly as boolean,
  visible: true,
  schedules: accountId === 1,
}));

let events: Stored[] | null = null;
let nextId = 100;
const answers = new Map<number, Answer>();
/** Messages whose event was added to a calendar. */
const kept = new Map<number, number>();
const ME = "niccolo@gmail.com";

function load(): Stored[] {
  if (events) return events;
  const monday = addDays(startOfDay(new Date()), -((new Date().getDay() + 6) % 7));
  const today = startOfDay(new Date());
  const add = (
    calendarId: number,
    summary: string,
    day: Date,
    from: number,
    length: number,
    extra: Partial<EventFields_Serialize> = {},
    more: Partial<Stored> = {},
  ): Stored => {
    const start = atMinutes(day, from * 60);
    return {
      id: nextId++,
      calendarId,
      fields: { ...emptyFields(start, start + length * 60 * MINUTE), summary, ...extra },
      organizer: null,
      myAnswer: null,
      skip: [],
      ...more,
    };
  };
  const whole = (calendarId: number, summary: string, first: Date, days: number): Stored => ({
    ...add(calendarId, summary, first, 0, 1),
    fields: { ...emptyFields(utcDay(first), utcDay(first) + days * DAY, true), summary },
  });
  const rule = (days: string) => ({ recurrence: [`RRULE:FREQ=WEEKLY;BYDAY=${days}`] });
  const soon = Math.min(21, new Date().getHours() + 1);
  events = [
    add(4, "Sistemi operativi", addDays(monday, -28), 8.5, 1.5, {
      ...rule("MO,WE"),
      location: "Aula 5D",
    }),
    add(4, "Basi di dati", addDays(monday, -27), 10, 1.5, {
      ...rule("TU,TH"),
      location: "Aula 12A",
    }),
    add(4, "Laboratorio di reti", addDays(monday, -24), 14.5, 3, {
      ...rule("FR"),
      location: "LAIB 3",
    }),
    add(
      1,
      "Revisione del progetto",
      today,
      soon,
      1,
      {
        attendees: [
          { name: "Niccolò", email: ME, answer: "accepted", optional: false },
          {
            name: "Giulia Bianchi",
            email: "giulia.bianchi@gmail.com",
            answer: "accepted",
            optional: false,
          },
          {
            name: "Luca Ferrari",
            email: "luca.ferrari@icloud.com",
            answer: "needsAction",
            optional: false,
          },
        ],
        description: "Punti aperti:\n- interfaccia\n- consegna di venerdì",
        call: { kind: "link", url: "https://meet.google.com/abc-defg-hij" },
      },
      {
        organizer: { name: "Niccolò", email: ME },
      },
    ),
    add(
      1,
      "Ricevimento prof. Rossi",
      addDays(today, 1),
      11,
      0.5,
      {
        location: "Ufficio 214",
        attendees: [
          {
            name: "Mario Rossi",
            email: "mario.rossi@polito.it",
            answer: "accepted",
            optional: false,
          },
          { name: null, email: ME, answer: "needsAction", optional: false },
        ],
      },
      {
        organizer: { name: "Mario Rossi", email: "mario.rossi@polito.it" },
        myAnswer: "needsAction",
      },
    ),
    add(1, "Palestra", addDays(monday, -7), 18.5, 1.25, rule("MO,TH")),
    add(1, "Studio in biblioteca", addDays(monday, 1), 10.5, 2),
    add(2, "Cena da nonna", addDays(monday, 5), 20, 2, { location: "Via Garibaldi 12, Torino" }),
    add(5, "Idraulico", addDays(monday, 2), 9, 1),
    add(2, "Concerto", today, 22, 4, { location: "Hiroshima Mon Amour" }),
    add(5, "Trasferta a Milano", addDays(today, 1), 14, 44),
    whole(5, "Weekend in montagna", addDays(monday, 5), 2),
    whole(2, "Compleanno di Sara", addDays(today, 3), 1),
    whole(3, "Natale", new Date(today.getFullYear(), 11, 25), 1),
    whole(3, "Capodanno", new Date(today.getFullYear() + 1, 0, 1), 1),
  ];
  return events;
}

/** Starts of the occurrences before `to`. */
function starts(e: Stored, to: number): number[] {
  const { when, recurrence } = e.fields;
  const rule = parseRule(recurrence);
  if (rule === null || rule === "other") return [when.start];
  const first = new Date(when.start);
  const clock = first.getHours() * 60 + first.getMinutes();
  const moment = (d: Date) => (when.allDay ? utcDay(d) : atMinutes(d, clock));
  const last = rule.end.kind === "until" ? addDays(rule.end.day, 1).getTime() : Infinity;
  const count = rule.end.kind === "count" ? rule.end.count : 5000;
  const out: number[] = [];
  const day0 = startOfDay(first);
  for (let i = 0; i < 5000 && out.length < count; i++) {
    let days: Date[];
    const n = i * rule.interval;
    if (rule.freq === "WEEKLY") {
      const week = addDays(day0, -((day0.getDay() + 6) % 7) + n * 7);
      const on = rule.days.length > 0 ? rule.days : [WEEKDAYS[day0.getDay()]!];
      days = Array.from({ length: 7 }, (_, d) => addDays(week, d)).filter(
        (d) => d >= day0 && on.includes(WEEKDAYS[d.getDay()]!),
      );
    } else if (rule.freq === "DAILY") days = [addDays(day0, n)];
    else days = [addMonths(day0, rule.freq === "MONTHLY" ? n : n * 12)];
    for (const d of days) {
      const at = moment(d);
      if (at >= to || at >= last) return out;
      if (out.length < count) out.push(at);
    }
  }
  return out;
}

function calendarOf(e: Stored): Calendar_Serialize {
  return calendars.find((c) => c.id === e.calendarId)!;
}

function editable(e: Stored): boolean {
  return !calendarOf(e).readOnly && (e.organizer === null || e.organizer.email === ME);
}

const callUrl = (f: EventFields_Serialize) => (f.call?.kind === "link" ? f.call.url : null);

/** As Google does: the link comes when the event is saved. */
const withMeet = (f: EventFields_Serialize): EventFields_Serialize =>
  f.call?.kind === "meet"
    ? { ...f, call: { kind: "link", url: "https://meet.google.com/new-link-abc" } }
    : f;

function occurrence(e: Stored, start: number, at: number | null): Occurrence_Serialize {
  const { when, summary, location, busy, attendees } = e.fields;
  return {
    id: e.id,
    at,
    calendarId: e.calendarId,
    summary,
    location,
    start,
    end: start + when.end - when.start,
    allDay: when.allDay,
    status: "confirmed",
    myAnswer: e.myAnswer,
    busy,
    guests: attendees.length,
    conferenceUrl: callUrl(e.fields),
    editable: editable(e),
  };
}

function between(from: number, to: number, visible = true): Occurrence_Serialize[] {
  return load()
    .filter((e) => !visible || calendarOf(e).visible)
    .flatMap((e) => {
      const repeats = e.fields.recurrence.length > 0;
      const length = e.fields.when.end - e.fields.when.start;
      return starts(e, to)
        .filter((s) => s + length > from && s < to && !e.skip.includes(s))
        .map((s) => occurrence(e, s, repeats ? s : null));
    })
    .sort((a, b) => a.start - b.start || b.end - a.end);
}

function find(id: number): Stored {
  const e = load().find((x) => x.id === id);
  if (!e) throw { kind: "notFound", message: "L'evento non c'è più" };
  return e;
}

/** Ends a series before one of its days. */
function endBefore(e: Stored, at: number) {
  const rule = parseRule(e.fields.recurrence);
  if (rule === null || rule === "other") return;
  const day = addDays(startOfDay(at), -1);
  e.fields = {
    ...e.fields,
    recurrence: writeRule({ ...rule, end: { kind: "until", day } }, e.fields.when.allDay),
  };
}

export const mockCalendar = {
  list: () => calendars.map((c) => ({ ...c })),
  set(id: number, visible: boolean, color: string | null) {
    const c = calendars.find((x) => x.id === id)!;
    Object.assign(c, { visible, color: color ?? c.color });
  },
  events: between,
  search(text: string): Occurrence_Serialize[] {
    const q = text.trim().toLowerCase();
    if (!q) return [];
    const now = Date.now();
    return between(now - 60 * DAY, now + 180 * DAY, false)
      .filter((o) => `${o.summary} ${o.location}`.toLowerCase().includes(q))
      .sort((a, b) => Number(a.end < now) - Number(b.end < now) || a.start - b.start)
      .slice(0, 50);
  },
  event(id: number, at: number | null): EventDetail_Serialize {
    const e = find(id);
    const { when } = e.fields;
    const start = at ?? when.start;
    return {
      id,
      at,
      calendarId: e.calendarId,
      fields: { ...e.fields, when: { ...when, start, end: start + when.end - when.start } },
      status: "confirmed",
      organizer: e.organizer,
      myAnswer: e.myAnswer,
      conferenceUrl: callUrl(e.fields),
      editable: editable(e),
    };
  },
  create(calendar: number, given: EventFields_Serialize): number {
    const fields = withMeet(given);
    const id = nextId++;
    load().push({
      id,
      calendarId: calendar,
      fields,
      organizer: null,
      myAnswer: null,
      skip: [],
    });
    return id;
  },
  update(
    id: number,
    at: number | null,
    scope: Scope,
    given: EventFields_Serialize,
    calendar: number,
  ): number {
    const fields = withMeet(given);
    const e = find(id);
    if (at === null) {
      Object.assign(e, { fields, calendarId: calendar });
      return id;
    }
    if (scope === "all") {
      const by = fields.when.start - at;
      const length = fields.when.end - fields.when.start;
      const start = e.fields.when.start + by;
      Object.assign(e, {
        calendarId: calendar,
        fields: { ...fields, when: { ...fields.when, start, end: start + length } },
      });
      return id;
    }
    if (scope === "one") {
      e.skip.push(at);
      return mockCalendar.create(calendar, { ...fields, recurrence: [] });
    }
    endBefore(e, at);
    return mockCalendar.create(calendar, fields);
  },
  remove(id: number, at: number | null, scope: Scope) {
    const e = find(id);
    if (at !== null && scope === "one") e.skip.push(at);
    else if (at !== null && scope === "following") endBefore(e, at);
    else events = load().filter((x) => x !== e);
  },
  respond(id: number, answer: Answer) {
    find(id).myAnswer = answer;
  },
  invite(message: number): Invite_Serialize {
    const start = atMinutes(addDays(startOfDay(new Date()), 2), 15 * 60);
    return {
      kind: "request",
      fields: {
        ...emptyFields(start, start + 90 * MINUTE),
        summary: "Consegna del progetto",
        location: "Aula 7I",
        attendees: [
          { name: null, email: ME, answer: answers.get(message) ?? "needsAction", optional: false },
        ],
      },
      organizer: { name: "Mario Rossi", email: "mario.rossi@polito.it" },
      myAnswer: answers.get(message) ?? "needsAction",
      conferenceUrl: null,
      event: kept.get(message) ?? null,
      eventAt: null,
      conflicts: between(start, start + 90 * MINUTE).filter((o) => !o.allDay),
    };
  },
  respondInvite(message: number, answer: Answer) {
    answers.set(message, answer);
  },
  addInvite(message: number, calendar: number) {
    const { fields } = mockCalendar.invite(message);
    kept.set(message, mockCalendar.create(calendar, { ...fields, attendees: [] }));
  },
};
