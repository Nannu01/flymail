/** The filters of the search one can press: apart from the words, so that these stay readable. */
import {
  CalendarRange,
  FileText,
  Image as ImageIcon,
  Mail,
  Paperclip,
  Send,
  Star,
  type LucideIcon,
} from "lucide-react";

import { GROUPS, kindToken } from "@/features/ai/found-data";

export type QuickToken = { token: string; label: string; icon: LucideIcon };

export const QUICK: QuickToken[] = [
  { token: "is:nonletto", label: "Da leggere", icon: Mail },
  { token: "is:speciale", label: "Speciali", icon: Star },
  { token: "ha:allegato", label: "Con allegati", icon: Paperclip },
  { token: "ha:pdf", label: "PDF", icon: FileText },
  { token: "ha:immagine", label: "Foto", icon: ImageIcon },
  { token: "newer_than:7d", label: "Ultimi 7 giorni", icon: CalendarRange },
  { token: "newer_than:30d", label: "Ultimo mese", icon: CalendarRange },
  { token: "in:inviati", label: "Inviati", icon: Send },
];

const KNOWN = new Set([
  ...QUICK.map((q) => q.token),
  ...GROUPS.flatMap((g) => [g.token, ...g.kinds.map(kindToken)]),
]);

/** Takes out of a search the filters that have a button. With an `OR` it stays as it is. */
export function takeTokens(query: string): { words: string; tokens: string[] } {
  const parts = query.trim().split(/\s+/).filter(Boolean);
  if (parts.includes("OR") || query.includes('"')) return { words: query.trim(), tokens: [] };
  const tokens = [...new Set(parts.filter((p) => KNOWN.has(p)))];
  return { words: parts.filter((p) => !KNOWN.has(p)).join(" "), tokens };
}

/** Only one kind, or group, and one period make sense at a time. */
export function toggleToken(tokens: string[], token: string): string[] {
  if (tokens.includes(token)) return tokens.filter((t) => t !== token);
  const family = token.split(":")[0]!;
  const alone = family === "card" || family === "newer_than";
  return [...(alone ? tokens.filter((t) => !t.startsWith(`${family}:`)) : tokens), token];
}

const KEY = "flymail.search.recent";
const KEEP = 6;

/** The last searches, on this device only. */
export function recentSearches(): string[] {
  try {
    return (JSON.parse(localStorage.getItem(KEY) ?? "[]") as string[]).slice(0, KEEP);
  } catch {
    return [];
  }
}

const save = (all: string[]) => {
  try {
    localStorage.setItem(KEY, JSON.stringify(all.slice(0, KEEP)));
  } catch {
    // Without memory one writes it again.
  }
};

export function rememberSearch(query: string) {
  const text = query.trim();
  if (text.length < 2) return;
  save([text, ...recentSearches().filter((q) => q.toLowerCase() !== text.toLowerCase())]);
}

export const forgetSearch = (query: string) => save(recentSearches().filter((q) => q !== query));
