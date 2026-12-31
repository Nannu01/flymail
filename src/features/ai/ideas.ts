/**
 * What to ask the AI, out of what is really there: the message on screen, who is waiting for an
 * answer, the next appointment, and what the user asked before, in their own words.
 */
import {
  Archive,
  CalendarPlus,
  Coffee,
  FileQuestion,
  History,
  ListTodo,
  MailQuestionMark,
  Newspaper,
  Reply,
  Sunrise,
  UserPlus,
  Users,
  Video,
  type LucideIcon,
} from "lucide-react";

export type Idea = { icon: LucideIcon; text: string; again?: true };

export type Facts = {
  section: string;
  /** Open or selected. */
  threads: { from: string; subject: string; person: boolean; invite: boolean }[];
  /** Unread, from people, the newest first. */
  waiting: { from: string; subject: string }[];
  newsletters: number;
  notifications: number;
  /** The next appointment with a time. */
  next: { title: string; when: string; guests: boolean } | null;
  /** Asked before, the last first. */
  asked: string[];
};

const MOST = 5;
/** Of these, the ones the user asked before. */
const AGAIN = 2;

/** "Anna Bianchi" → "Anna"; an office keeps its whole name. */
export const shortName = (name: string) => {
  const words = name.trim().split(/\s+/);
  const person = words.length === 2 && words.every((w) => /^\p{Lu}[\p{Ll}'’-]+$/u.test(w));
  return person ? words[0]! : name.trim();
};

const cut = (text: string, most = 42) => {
  const clean = text.replace(/^((re|r|fwd?|i|fw)\s*:\s*)+/i, "").trim();
  return clean.length > most ? `${clean.slice(0, most - 1).trimEnd()}…` : clean;
};

export function ideasFor(f: Facts): Idea[] {
  const out: Idea[] = [];
  const add = (icon: LucideIcon, text: string) => out.push({ icon, text });
  const [open] = f.threads;
  const first = f.waiting[0];
  const answer = () =>
    first &&
    add(Reply, `Prepara una risposta a ${shortName(first.from)} su «${cut(first.subject)}»`);
  const cleaning = () => {
    if (f.newsletters > 1) add(Newspaper, `Archivia le ${f.newsletters} newsletter da leggere`);
    else if (f.notifications > 3)
      add(Archive, "Archivia le notifiche più vecchie di una settimana");
  };
  const meeting = () => {
    const who = f.threads.find((t) => t.person)?.from ?? first?.from;
    if (who)
      add(
        Video,
        `Invita ${shortName(who)} su Meet domani alle 15 per un'ora, con il link nella mail`,
      );
  };
  const next = () =>
    f.next &&
    add(FileQuestion, `Che cosa mi serve sapere per «${cut(f.next.title)}» ${f.next.when}?`);

  if (f.threads.length > 1) {
    add(ListTodo, `Riassumi queste ${f.threads.length} conversazioni e dimmi che cosa devo fare`);
    add(Archive, "Archivia quelle che non hanno bisogno di una risposta");
  } else if (open) {
    add(ListTodo, "Che cosa devo fare per questa mail, ed entro quando?");
    if (open.person) add(Reply, `Rispondi a ${shortName(open.from)} che va bene e ringrazia`);
    add(CalendarPlus, "Metti in calendario le date di questa mail");
    if (open.person) meeting();
  } else if (f.section === "calendar") {
    next();
    add(Coffee, "Quando ho due ore libere questa settimana?");
    add(CalendarPlus, "Blocca due ore per studiare domani, dove sono libero");
    meeting();
  } else if (f.section === "contacts") {
    add(Users, "Con chi ho scritto di più questo mese?");
    add(UserPlus, "Aggiungi ai contatti le persone a cui ho risposto questa settimana");
    meeting();
  } else {
    answer();
    if (f.section === "home") next();
    else add(MailQuestionMark, "Chi aspetta ancora una mia risposta?");
    cleaning();
    if (f.section === "home") add(Sunrise, "Che cosa ho in programma domani?");
    meeting();
  }

  const again = f.asked
    .filter((text) => !out.some((i) => i.text.toLowerCase() === text.toLowerCase()))
    .slice(0, AGAIN)
    .map((text): Idea => ({ icon: History, text, again: true }));
  return [...out.slice(0, MOST - again.length), ...again];
}

const KEY = "flymail.ai.asked";
const KEEP = 30;

/** Asked before, the most useful first: what comes back often, then the last ones. */
export function askedBefore(): string[] {
  try {
    const all = JSON.parse(localStorage.getItem(KEY) ?? "[]") as { text: string; n: number }[];
    return all
      .map((a, i) => ({ ...a, i }))
      .sort((a, b) => Math.min(b.n, 5) - Math.min(a.n, 5) || a.i - b.i)
      .map((a) => a.text);
  } catch {
    return [];
  }
}

/** Kept on this device only. What was said about something on screen would mean nothing later. */
export function remember(text: string) {
  const words = text.trim();
  if (
    words.length < 8 ||
    words.length > 140 ||
    words.includes("\n") ||
    /\bquest[aeio]\b/i.test(words)
  )
    return;
  try {
    const all = JSON.parse(localStorage.getItem(KEY) ?? "[]") as { text: string; n: number }[];
    const old = all.find((a) => a.text.toLowerCase() === words.toLowerCase());
    const rest = all.filter((a) => a !== old);
    const next = [{ text: words, n: (old?.n ?? 0) + 1 }, ...rest].slice(0, KEEP);
    localStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    // Without memory the others are enough.
  }
}

export function forget(text: string) {
  try {
    const all = JSON.parse(localStorage.getItem(KEY) ?? "[]") as { text: string }[];
    localStorage.setItem(KEY, JSON.stringify(all.filter((a) => a.text !== text)));
  } catch {
    // Nothing to forget.
  }
}
