/** The permissions of the agents, in words (docs/SECURITY.md §5.3). */
import type { Area, Level, ProfileSettings } from "@/lib/bindings";

export const LEVELS: { id: Level; label: string; hint: string }[] = [
  { id: "none", label: "Nessuno", hint: "L'account non esiste per l'agente." },
  { id: "read", label: "Sola lettura", hint: "Legge e cerca, non cambia nulla." },
  { id: "drafts", label: "Lettura e bozze", hint: "Legge e prepara bozze: a inviarle pensi tu." },
  {
    id: "confirm",
    label: "Con conferma",
    hint: "Fa tutto, ma ti chiede prima di inviare, cestinare, eliminare, scrivere agli invitati o cambiare molte cose insieme.",
  },
  { id: "full", label: "Completo", hint: "Fa tutto senza chiedere." },
];

export const AREAS: { id: Area; label: string }[] = [
  { id: "mail", label: "Posta" },
  { id: "calendar", label: "Calendario" },
  { id: "contacts", label: "Contatti" },
];

/** Drafts exist only for mail. */
export const levelsFor = (area: Area) => LEVELS.filter((l) => l.id !== "drafts" || area === "mail");

export const levelLabel = (level: Level) => LEVELS.find((l) => l.id === level)!.label;

export const NEW_PROFILE: ProfileSettings = {
  name: "",
  level: "confirm",
  grants: [],
  deletePermanently: false,
  bulk: 10,
};

/** The grants with one changed; `null` goes back to the level of the profile. */
export function withGrant(
  p: ProfileSettings,
  accountId: number,
  area: Area,
  level: Level | null,
): ProfileSettings {
  const grants = p.grants.filter((g) => g.accountId !== accountId || g.area !== area);
  if (level) grants.push({ accountId, area, level });
  return { ...p, grants };
}

/** The profile lets an agent act without asking somewhere. */
export const isFull = (p: ProfileSettings) =>
  p.level === "full" || p.grants.some((g) => g.level === "full");

/** The profile makes an agent ask before the important actions somewhere. */
export const asks = (p: ProfileSettings) =>
  p.level === "confirm" || p.grants.some((g) => g.level === "confirm");

export const OUTCOMES: Record<string, { label: string; tone: string }> = {
  ok: { label: "Fatto", tone: "var(--success)" },
  approved: { label: "Approvato", tone: "var(--success)" },
  pending_approval: { label: "In attesa di te", tone: "var(--warning)" },
  rejected: { label: "Rifiutato", tone: "var(--destructive)" },
  expired: { label: "Scaduto", tone: "var(--muted-foreground)" },
  denied: { label: "Non permesso", tone: "var(--destructive)" },
  rate_limited: { label: "Troppo spesso", tone: "var(--warning)" },
  error: { label: "Non riuscito", tone: "var(--muted-foreground)" },
};
