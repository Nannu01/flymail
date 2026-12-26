/** The permissions of the agents, in words (docs/SECURITY.md §5.3). */
import {
  Ban,
  BookUser,
  CalendarDays,
  CircleCheck,
  CircleSlash,
  CircleX,
  Eye,
  Gauge,
  Hourglass,
  Mail,
  PenLine,
  ShieldCheck,
  ThumbsUp,
  TimerOff,
  TriangleAlert,
  Zap,
  type LucideIcon,
} from "lucide-react";

import type { Area, Level, ProfileSettings } from "@/lib/bindings";

export const LEVELS: { id: Level; icon: LucideIcon; label: string; hint: string }[] = [
  { id: "none", icon: Ban, label: "Nessuno", hint: "L'account non esiste per l'agente." },
  { id: "read", icon: Eye, label: "Sola lettura", hint: "Legge e cerca, non cambia nulla." },
  {
    id: "drafts",
    icon: PenLine,
    label: "Lettura e bozze",
    hint: "Legge e prepara bozze: a inviarle pensi tu.",
  },
  {
    id: "confirm",
    icon: ShieldCheck,
    label: "Con conferma",
    hint: "Fa tutto, ma ti chiede prima di inviare, cestinare, eliminare, scrivere agli invitati o cambiare molte cose insieme.",
  },
  { id: "full", icon: Zap, label: "Completo", hint: "Fa tutto senza chiedere." },
];

export const AREAS: { id: Area; icon: LucideIcon; label: string }[] = [
  { id: "mail", icon: Mail, label: "Posta" },
  { id: "calendar", icon: CalendarDays, label: "Calendario" },
  { id: "contacts", icon: BookUser, label: "Contatti" },
];

/** Drafts exist only for mail. */
export const levelsFor = (area: Area) => LEVELS.filter((l) => l.id !== "drafts" || area === "mail");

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

export const OUTCOMES: Record<string, { icon: LucideIcon; label: string; tone: string }> = {
  ok: { icon: CircleCheck, label: "Fatto", tone: "var(--success)" },
  approved: { icon: ThumbsUp, label: "Approvato", tone: "var(--success)" },
  pending_approval: { icon: Hourglass, label: "In attesa di te", tone: "var(--warning)" },
  rejected: { icon: CircleX, label: "Rifiutato", tone: "var(--destructive)" },
  expired: { icon: TimerOff, label: "Scaduto", tone: "var(--muted-foreground)" },
  denied: { icon: CircleSlash, label: "Non permesso", tone: "var(--destructive)" },
  rate_limited: { icon: Gauge, label: "Troppo spesso", tone: "var(--warning)" },
  error: { icon: TriangleAlert, label: "Non riuscito", tone: "var(--muted-foreground)" },
};
