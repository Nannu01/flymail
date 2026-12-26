import { BookUser, CalendarDays, House, Mail, type LucideIcon } from "lucide-react";

import type { Section } from "@/features/mail/store";

export const SECTIONS: { id: Section; label: string; icon: LucideIcon }[] = [
  { id: "home", label: "Home", icon: House },
  { id: "mail", label: "Posta", icon: Mail },
  { id: "calendar", label: "Calendario", icon: CalendarDays },
  { id: "contacts", label: "Contatti", icon: BookUser },
];
