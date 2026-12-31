/** What the AI is doing, as the backend tells it, in words and icons. */
import {
  Archive,
  ArchiveRestore,
  BookUser,
  CalendarDays,
  CalendarMinus,
  CalendarPlus,
  CalendarSearch,
  FileText,
  Folder,
  Forward,
  Inbox,
  Layers,
  LayoutTemplate,
  Mail,
  MailCheck,
  MailOpen,
  MailSearch,
  Paperclip,
  PenLine,
  Reply,
  Send,
  Star,
  Tag,
  Trash2,
  UserMinus,
  UserPen,
  UserPlus,
  UserSearch,
  Wrench,
  type LucideIcon,
} from "lucide-react";

import { isTauri } from "@/lib/tauri";

import { mockDoing } from "./mock-ai";

/** The event `assistant` (src-tauri/src/ai/assistant.rs). */
export type Doing = {
  id: number;
  /** The waiting step that has just been started. */
  step: number | null;
  tool: string;
  args: Record<string, unknown>;
  /** `ready`: prepared, it waits for the user. */
  state: "running" | "ready" | "done" | "failed";
};

/** Calls back at each step; returns how to stop. */
export function onDoing(tell: (d: Doing) => void): () => void {
  if (!isTauri) {
    mockDoing.add(tell);
    return () => void mockDoing.delete(tell);
  }
  let off: (() => void) | null = null;
  let gone = false;
  void import("@tauri-apps/api/event").then(async ({ listen }) => {
    const un = await listen<Doing>("assistant", ({ payload }) => tell(payload));
    if (gone) un();
    else off = un;
  });
  return () => {
    gone = true;
    off?.();
  };
}

/** While it happens, once it has, while it waits for the user, and when they start it. */
type Look = { icon: LucideIcon; now: string; done: string; ready: string; starting: string };
const look = (icon: LucideIcon, now: string, done: string, ready = done, starting = now): Look => ({
  icon,
  now,
  done,
  ready,
  starting,
});

const TOOLS: Record<string, Look> = {
  list_accounts: look(BookUser, "Guardo i tuoi account", "Account controllati"),
  list_folders: look(Folder, "Guardo le cartelle", "Cartelle controllate"),
  search_mail: look(MailSearch, "Cerco nella posta", "Ho cercato nella posta"),
  list_threads: look(Inbox, "Scorro le conversazioni", "Conversazioni controllate"),
  get_thread: look(MailOpen, "Leggo la conversazione", "Conversazione letta"),
  get_message: look(MailOpen, "Leggo il messaggio", "Messaggio letto"),
  get_attachment: look(Paperclip, "Apro l'allegato", "Allegato letto"),
  list_templates: look(LayoutTemplate, "Guardo i tuoi modelli", "Modelli controllati"),
  list_calendars: look(CalendarDays, "Guardo i calendari", "Calendari controllati"),
  list_events: look(CalendarSearch, "Guardo gli impegni", "Impegni controllati"),
  get_event: look(CalendarDays, "Leggo l'evento", "Evento letto"),
  search_contacts: look(UserSearch, "Cerco tra i contatti", "Ho cercato tra i contatti"),
  get_contact: look(BookUser, "Leggo il contatto", "Contatto letto"),
  create_draft: look(PenLine, "Scrivo la bozza", "Bozza scritta", "Bozza pronta"),
  update_draft: look(PenLine, "Correggo la bozza", "Bozza corretta", "Correzione pronta"),
  delete_draft: look(Trash2, "Elimino la bozza", "Bozza eliminata", "Bozza da eliminare"),
  send_message: look(
    Send,
    "Preparo il messaggio",
    "Messaggio inviato",
    "Messaggio pronto",
    "Invio il messaggio",
  ),
  reply: look(
    Reply,
    "Scrivo la risposta",
    "Risposta inviata",
    "Risposta pronta",
    "Invio la risposta",
  ),
  forward: look(
    Forward,
    "Preparo l'inoltro",
    "Messaggio inoltrato",
    "Inoltro pronto",
    "Inoltro il messaggio",
  ),
  move_to_folder: look(
    Folder,
    "Sposto le conversazioni",
    "Conversazioni spostate",
    "Conversazioni da spostare",
  ),
  archive: look(
    Archive,
    "Archivio le conversazioni",
    "Conversazioni archiviate",
    "Conversazioni da archiviare",
  ),
  trash: look(
    Trash2,
    "Cestino le conversazioni",
    "Conversazioni cestinate",
    "Conversazioni da cestinare",
  ),
  restore_from_trash: look(
    ArchiveRestore,
    "Riprendo dal cestino",
    "Riprese dal cestino",
    "Da riprendere dal cestino",
  ),
  delete_permanently: look(
    Trash2,
    "Elimino per sempre",
    "Eliminate per sempre",
    "Da eliminare per sempre",
  ),
  set_labels: look(Tag, "Metto le etichette", "Etichette messe", "Etichette da mettere"),
  mark_read: look(MailCheck, "Segno come letti", "Segnati come letti", "Da segnare come letti"),
  mark_unread: look(
    Mail,
    "Segno come non letti",
    "Segnati come non letti",
    "Da segnare come non letti",
  ),
  star: look(Star, "Segno come speciali", "Segnati come speciali", "Da segnare come speciali"),
  set_category: look(Layers, "Cambio la categoria", "Categoria cambiata", "Categoria da cambiare"),
  create_event: look(
    CalendarPlus,
    "Preparo l'evento",
    "Evento creato",
    "Evento pronto",
    "Creo l'evento",
  ),
  update_event: look(CalendarDays, "Modifico l'evento", "Evento modificato", "Modifica pronta"),
  delete_event: look(CalendarMinus, "Tolgo l'evento", "Evento tolto", "Evento da togliere"),
  respond_to_event: look(MailCheck, "Rispondo all'invito", "Risposta inviata", "Risposta pronta"),
  create_contact: look(
    UserPlus,
    "Preparo il contatto",
    "Contatto creato",
    "Contatto pronto",
    "Creo il contatto",
  ),
  update_contact: look(UserPen, "Modifico il contatto", "Contatto modificato", "Modifica pronta"),
  delete_contact: look(UserMinus, "Tolgo il contatto", "Contatto tolto", "Contatto da togliere"),
};
const OTHER = look(Wrench, "Ci lavoro", "Fatto");
export const ICON_OF = (tool: string): LucideIcon => TOOLS[tool]?.icon ?? FileText;

export function lookOf(d: Doing): { icon: LucideIcon; text: string; about: string } {
  const { icon, now, done, ready, starting } = TOOLS[d.tool] ?? OTHER;
  const doing = d.step === null ? now : starting;
  const text = { running: doing, ready, done, failed: `${doing}: non riuscito` }[d.state];
  return { icon, text, about: aboutOf(d.args) };
}

/**
 * What the user has started, one at a time: on this device most of it takes an instant, and
 * nobody would see it happen.
 */
export function paced(show: (d: Doing) => void, gap: number) {
  let at = 0;
  return {
    push(d: Doing) {
      const now = performance.now();
      at = Math.max(now, d.state === "running" ? at : at + gap);
      setTimeout(() => show(d), at - now);
    },
    /** When everything has been shown. */
    shown: () => new Promise((done) => setTimeout(done, Math.max(0, at - performance.now()) + 60)),
  };
}

const DAYS = new Intl.DateTimeFormat("it-IT", { day: "numeric", month: "short" });

/** "2027-01-04T15:00" → "4 gen". */
const day = (text: string) => {
  const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(text);
  return m ? DAYS.format(new Date(+m[1]!, +m[2]! - 1, +m[3]!)) : text;
};

/** What a step is about, in a few words. */
export function aboutOf(args: Record<string, unknown>): string {
  const text = (key: string) => (typeof args[key] === "string" ? args[key].trim() : "");
  const query = text("query");
  if (query) return searchWords(query);
  const name = text("subject") || text("summary") || text("name") || text("filename");
  if (name) return `«${name}»`;
  const [start, end] = [text("start"), text("end")];
  if (start) return end && day(end) !== day(start) ? `${day(start)} – ${day(end)}` : day(start);
  if (Array.isArray(args.ids) && args.ids.length > 1) return `${args.ids.length} in tutto`;
  return "";
}

const SAID: [RegExp, string | ((value: string) => string)][] = [
  [/^is:unread$/, "non letti"],
  [/^is:read$/, "già letti"],
  [/^is:starred$/, "speciali"],
  [/^has:attachment$/, "con allegati"],
  [/^from:(.+)$/, (v) => `da ${v}`],
  [/^to:(.+)$/, (v) => `a ${v}`],
  [/^subject:(.+)$/, (v) => `oggetto «${v}»`],
  [/^newer_than:(\d+)d$/, (v) => (v === "1" ? "ultimo giorno" : `ultimi ${v} giorni`)],
  [/^older_than:(\d+)d$/, (v) => `più vecchi di ${v} giorni`],
  [/^after:(.+)$/, (v) => `dal ${day(v.replaceAll("/", "-"))}`],
  [/^before:(.+)$/, (v) => `fino al ${day(v.replaceAll("/", "-"))}`],
  [/^category:people$/, "persone"],
  [/^category:communications$/, "comunicazioni"],
  [/^category:notifications$/, "notifiche"],
  [/^category:newsletters$/, "newsletter"],
];

/** "is:unread from:anna" → "non letti, da anna". */
export function searchWords(query: string): string {
  const parts = query.match(/[^\s"]*"[^"]*"|\S+/g) ?? [];
  const words: string[] = [];
  const said: string[] = [];
  for (const part of parts) {
    const plain = part.replaceAll('"', "");
    const found = SAID.map(([re, to]) => {
      const m = re.exec(plain);
      return m && (typeof to === "string" ? to : to(m[1]!));
    }).find(Boolean);
    if (found) said.push(found);
    // An operator without a translation would only be noise.
    else if (!/^-?\w+:/.test(plain) && !/^(OR|AND)$/.test(plain)) words.push(plain);
  }
  return [words.length > 0 ? `«${words.join(" ")}»` : "", ...said].filter(Boolean).join(", ");
}
