import { Bell, Megaphone, Newspaper, User, type LucideIcon } from "lucide-react";

import type { Category } from "./types";

/** Smart Inbox categories, in their default order (docs/UI_SPEC.md §4.2). */
export const CATEGORY_INFO: Record<Category, { label: string; icon: LucideIcon }> = {
  people: { label: "Persone", icon: User },
  communications: { label: "Comunicazioni", icon: Megaphone },
  notifications: { label: "Notifiche", icon: Bell },
  newsletters: { label: "Newsletter", icon: Newspaper },
};

export const CATEGORY_ORDER: Category[] = [
  "people",
  "communications",
  "notifications",
  "newsletters",
];
