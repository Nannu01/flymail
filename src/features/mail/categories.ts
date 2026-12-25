import { Bell, Megaphone, Newspaper, User, type LucideIcon } from "lucide-react";

import type { Category } from "./types";

interface CategoryInfo {
  label: string;
  icon: LucideIcon;
  /** Color of the icon. */
  tone: string;
  /** Behind a number: the text on it stays as dark as the rest. */
  pill: string;
}

/** Smart Inbox categories, in their default order (docs/UI_SPEC.md §4.2). */
export const CATEGORY_INFO: Record<Category, CategoryInfo> = {
  people: { label: "Persone", icon: User, tone: "text-primary", pill: "bg-primary/14" },
  communications: {
    label: "Comunicazioni",
    icon: Megaphone,
    tone: "text-communications",
    pill: "bg-communications/18",
  },
  notifications: {
    label: "Notifiche",
    icon: Bell,
    tone: "text-notifications",
    pill: "bg-notifications/18",
  },
  newsletters: {
    label: "Newsletter",
    icon: Newspaper,
    tone: "text-newsletters",
    pill: "bg-newsletters/16",
  },
};

export const CATEGORY_ORDER: Category[] = [
  "people",
  "communications",
  "notifications",
  "newsletters",
];
