import { Bell, Megaphone, Newspaper, User, type LucideIcon } from "lucide-react";

import type { CategoryScope } from "@/lib/bindings";

import type { Category } from "./types";

interface CategoryInfo {
  label: string;
  icon: LucideIcon;
  /** Color of the icon. */
  tone: string;
  /** Behind a number: the text on it stays as dark as the rest. */
  pill: string;
  /** The same color, for the styles that mix it. */
  color: string;
}

/** Smart Inbox categories, in their default order (docs/UI_SPEC.md §4.2). */
export const CATEGORY_INFO: Record<Category, CategoryInfo> = {
  people: {
    label: "Persone",
    icon: User,
    tone: "text-people",
    pill: "bg-people/14",
    color: "var(--people)",
  },
  communications: {
    label: "Comunicazioni",
    icon: Megaphone,
    tone: "text-communications",
    pill: "bg-communications/18",
    color: "var(--communications)",
  },
  notifications: {
    label: "Notifiche",
    icon: Bell,
    tone: "text-notifications",
    pill: "bg-notifications/18",
    color: "var(--notifications)",
  },
  newsletters: {
    label: "Newsletter",
    icon: Newspaper,
    tone: "text-newsletters",
    pill: "bg-newsletters/16",
    color: "var(--newsletters)",
  },
};

/** Why a message is in its category, from the reason the classifier writes. */
export function reasonText(reason: string | null): string {
  if (!reason) return "";
  const [kind, ...rest] = reason.split(":");
  const what = rest.join(":");
  if (kind === "user") return "L'hai spostato tu";
  if (kind === "learned")
    return what === "subject"
      ? "Come un messaggio simile che hai corretto"
      : "Come hai corretto altri messaggi di questo mittente";
  if (kind === "rule") return `Una tua regola per ${what.replace(/^(sender|domain|list_id):/, "")}`;
  if (kind === "provider") return "Lo dice Gmail";
  return REASONS[what] ?? "";
}

const REASONS: Record<string, string> = {
  "reply-to-you": "Risponde a un tuo messaggio",
  "you-wrote-to-sender": "Hai già scritto a questo mittente",
  "unsubscribe+bulk": "Invio di massa da cui ci si può disiscrivere",
  "mailing-list": "Arriva da una lista di discussione",
  "list-id": "Arriva da una lista",
  "auto-submitted": "Inviato da un programma",
  "organisation-broadcast": "Comunicazione della tua organizzazione",
  "noreply-sender": "Il mittente non accetta risposte",
  "transactional-subject": "L'oggetto parla di ordini, accessi o conferme",
  unsubscribe: "Ci si può disiscrivere",
  bulk: "Invio di massa",
  "many-recipients": "Ha molti destinatari",
  "no-automation-signals": "Sembra scritto da una persona",
};

export const CATEGORY_ORDER: Category[] = [
  "people",
  "communications",
  "notifications",
  "newsletters",
];

/** How far a change of category goes. */
export const SCOPES: { scope: CategoryScope; label: string }[] = [
  { scope: "similar", label: "Questo e i prossimi simili" },
  { scope: "message", label: "Solo questo messaggio" },
  { scope: "sender", label: "Sempre per questo mittente" },
  { scope: "domain", label: "Sempre per questo dominio" },
];
