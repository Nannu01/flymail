/** Variables of the templates (docs/UI_SPEC.md §9.2) and checks before sending. */
import type { Address } from "./addresses";

export const VARIABLES = ["nome", "cognome", "email", "mio_nome", "data", "oggi"] as const;
export type Variables = Partial<Record<(typeof VARIABLES)[number], string>>;

const PATTERN = /\{\{\s*([\p{L}_]+)\s*\}\}/gu;

export function variablesFor(
  recipient: Address | undefined,
  myName: string | null,
  now: Date = new Date(),
): Variables {
  const words = recipient?.name?.trim().split(/\s+/) ?? [];
  const vars: Variables = {
    data: now.toLocaleDateString("it-IT", { day: "2-digit", month: "2-digit", year: "numeric" }),
    oggi: now.toLocaleDateString("it-IT", { weekday: "long", day: "numeric", month: "long" }),
  };
  if (words[0]) vars.nome = words[0];
  if (words.length > 1) vars.cognome = words.slice(1).join(" ");
  if (recipient) vars.email = recipient.email;
  if (myName) vars.mio_nome = myName;
  return vars;
}

export const escapeHtml = (s: string) =>
  s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

/** Replaces the variables it knows; the others stay, to be filled by hand. */
export function fill(text: string, vars: Variables, html: boolean): string {
  return text.replace(PATTERN, (whole, name: string) => {
    const value = vars[name.toLowerCase() as keyof Variables];
    if (value === undefined) return whole;
    return html ? escapeHtml(value) : value;
  });
}

export function unresolved(text: string): string[] {
  return [...new Set([...text.matchAll(PATTERN)].map((m) => m[0]))];
}

/** The text talks about an attachment ("in allegato", "ti allego", "attached"). */
export function mentionsAttachment(text: string): boolean {
  return /\b(allegat[oaie]|allego|alleghiamo|attached|attachment)\b/i.test(text);
}

/** Suggested times for "Invia più tardi…". */
export function laterChoices(now: Date = new Date()): { label: string; at: Date }[] {
  const at = (days: number, hour: number) =>
    new Date(now.getFullYear(), now.getMonth(), now.getDate() + days, hour);
  const out: { label: string; at: Date }[] = [];
  if (now.getHours() < 17) out.push({ label: "Stasera", at: at(0, 18) });
  out.push({ label: "Domani mattina", at: at(1, 8) });
  if (now.getHours() < 12) out.push({ label: "Domani pomeriggio", at: at(1, 14) });
  const monday = (8 - now.getDay()) % 7 || 7;
  // On Sunday "tomorrow morning" is already Monday.
  if (monday > 1) out.push({ label: "Lunedì mattina", at: at(monday, 8) });
  return out;
}

/** How long to wait for an answer before saying that nobody gave one. */
export const FOLLOW_UPS: { label: string; days: number }[] = [
  { label: "1 giorno", days: 1 },
  { label: "3 giorni", days: 3 },
  { label: "1 settimana", days: 7 },
  { label: "2 settimane", days: 14 },
];

/** What the switch starts from. */
export const USUAL_FOLLOW_UP = 3;

export const followUpText = (days: number) =>
  `Ti avviso se nessuno risponde entro ${days === 1 ? "un giorno" : `${days} giorni`}`;
