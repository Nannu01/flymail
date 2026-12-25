/** Repeating events: from the iCalendar rule to a form and back (docs/UI_SPEC.md §10). */
import { capital, fromUtcDay, MINUTE, utcDay } from "./time";

export type Freq = "DAILY" | "WEEKLY" | "MONTHLY" | "YEARLY";
export type Rule = {
  freq: Freq;
  interval: number;
  /** `MO`…`SU`, weekly only. */
  days: string[];
  end: { kind: "never" } | { kind: "until"; day: Date } | { kind: "count"; count: number };
};

/** From Sunday, as `Date.getDay()` counts. */
export const WEEKDAYS = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"] as const;
export const WEEKDAY_NAMES: Record<string, string> = {
  MO: "lunedì",
  TU: "martedì",
  WE: "mercoledì",
  TH: "giovedì",
  FR: "venerdì",
  SA: "sabato",
  SU: "domenica",
};

const isRule = (line: string) => line.toUpperCase().startsWith("RRULE");

/** The rule of an event; `null` if it has none, `"other"` if the form cannot show it. */
export function parseRule(lines: string[]): Rule | "other" | null {
  const rules = lines.filter(isRule);
  if (rules.length === 0) return lines.some((l) => /^RDATE/i.test(l)) ? "other" : null;
  if (rules.length > 1) return "other";
  const rule: Rule = { freq: "DAILY", interval: 1, days: [], end: { kind: "never" } };
  for (const part of rules[0]!.slice(rules[0]!.indexOf(":") + 1).split(";")) {
    const [name = "", value = ""] = part.toUpperCase().split("=");
    if (name === "FREQ") {
      if (!["DAILY", "WEEKLY", "MONTHLY", "YEARLY"].includes(value)) return "other";
      rule.freq = value as Freq;
    } else if (name === "INTERVAL") rule.interval = Math.max(1, Number(value) || 1);
    else if (name === "COUNT") rule.end = { kind: "count", count: Number(value) || 1 };
    else if (name === "UNTIL") {
      const m = /^(\d{4})(\d\d)(\d\d)(?:T(\d\d)(\d\d)(\d\d)Z)?/.exec(value);
      if (!m) return "other";
      const [y, mo, d, h, mi] = m.slice(1).map((n) => Number(n ?? 0)) as number[];
      // A moment in UTC: its day here.
      const day = m[4] ? new Date(Date.UTC(y!, mo! - 1, d, h, mi)) : new Date(y!, mo! - 1, d);
      rule.end = { kind: "until", day: new Date(day.getFullYear(), day.getMonth(), day.getDate()) };
    } else if (name === "BYDAY") rule.days = value.split(",");
    else if (name === "WKST" || name === "") continue;
    else return "other";
  }
  // "The second Tuesday of the month" is beyond the form.
  if (rule.days.length > 0 && rule.freq !== "WEEKLY") return "other";
  return rule;
}

/** The lines of an event with a new rule. Cancelled days stay cancelled. */
export function writeRule(rule: Rule | null, allDay: boolean, old: string[] = []): string[] {
  if (!rule) return [];
  let line = `RRULE:FREQ=${rule.freq}`;
  if (rule.interval > 1) line += `;INTERVAL=${rule.interval}`;
  if (rule.freq === "WEEKLY" && rule.days.length > 0) {
    const order = [...WEEKDAYS.slice(1), "SU"];
    line += `;BYDAY=${[...rule.days].sort((a, b) => order.indexOf(a) - order.indexOf(b)).join(",")}`;
  }
  if (rule.end.kind === "count") line += `;COUNT=${rule.end.count}`;
  if (rule.end.kind === "until") {
    const { day } = rule.end;
    if (allDay) {
      line += `;UNTIL=${new Date(utcDay(day)).toISOString().slice(0, 10).replaceAll("-", "")}`;
    } else {
      // Until the end of that day, here.
      const last = new Date(day.getFullYear(), day.getMonth(), day.getDate() + 1).getTime();
      const text = new Date(last - MINUTE).toISOString().replace(/[-:]|\.\d+/g, "");
      line += `;UNTIL=${text}`;
    }
  }
  return [line, ...old.filter((l) => !isRule(l))];
}

/** The rule in words: "Ogni 2 settimane di lunedì e giovedì, fino al 30 giugno 2027". */
export function ruleText(lines: string[], start: number, allDay: boolean): string {
  const rule = parseRule(lines);
  if (rule === null) return "";
  if (rule === "other") return "Si ripete in giorni particolari";
  const day = allDay ? fromUtcDay(start) : new Date(start);
  const n = rule.interval;
  const names = rule.days.map((d) => WEEKDAY_NAMES[d] ?? d);
  const list = names.length > 1 ? `${names.slice(0, -1).join(", ")} e ${names.at(-1)}` : names[0];
  const workdays = rule.days.length === 5 && !rule.days.some((d) => d === "SA" || d === "SU");
  let text: string;
  if (rule.freq === "DAILY") text = n === 1 ? "ogni giorno" : `ogni ${n} giorni`;
  else if (rule.freq === "WEEKLY") {
    if (n === 1 && workdays) text = "ogni giorno feriale";
    else {
      text = n === 1 ? "ogni settimana" : `ogni ${n} settimane`;
      text += ` di ${list ?? WEEKDAY_NAMES[WEEKDAYS[day.getDay()]!]}`;
    }
  } else if (rule.freq === "MONTHLY")
    text = `${n === 1 ? "ogni mese" : `ogni ${n} mesi`} il giorno ${day.getDate()}`;
  else {
    const date = new Intl.DateTimeFormat("it-IT", { day: "numeric", month: "long" }).format(day);
    text = `${n === 1 ? "ogni anno" : `ogni ${n} anni`} il ${date}`;
  }
  if (rule.end.kind === "count")
    text += rule.end.count === 1 ? ", una volta" : `, ${rule.end.count} volte`;
  if (rule.end.kind === "until")
    text += `, fino al ${new Intl.DateTimeFormat("it-IT", { dateStyle: "long" }).format(rule.end.day)}`;
  return capital(text);
}
