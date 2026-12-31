/** The sections of the settings, in order. */
import {
  Bell,
  Bot,
  CalendarDays,
  Hand,
  House,
  Inbox,
  Info,
  Keyboard,
  LayoutTemplate,
  MonitorSmartphone,
  Palette,
  PenLine,
  RefreshCcwDot,
  RefreshCw,
  Settings2,
  Shield,
  Signature,
  SlidersHorizontal,
  Sparkles,
  UserRound,
  type LucideIcon,
} from "lucide-react";

import { isPhone } from "@/lib/platform";

export type SectionId =
  | "general"
  | "appearance"
  | "home"
  | "accounts"
  | "devices"
  | "inbox"
  | "gestures"
  | "compose"
  | "signatures"
  | "templates"
  | "calendar"
  | "notifications"
  | "privacy"
  | "shortcuts"
  | "ai"
  | "agents"
  | "updates"
  | "phone"
  | "advanced"
  | "about";

type Section = { id: SectionId; label: string; icon: LucideIcon };

/** The same everywhere, in the same order: what does not concern this device says so. */
export const GROUPS: { title: string; sections: Section[] }[] = [
  {
    title: "Flymail",
    sections: [
      { id: "general", label: "Generale", icon: Settings2 },
      { id: "appearance", label: "Aspetto", icon: Palette },
      { id: "home", label: "Home", icon: House },
      { id: "notifications", label: "Notifiche", icon: Bell },
      { id: "gestures", label: "Gesti", icon: Hand },
      { id: "shortcuts", label: "Scorciatoie", icon: Keyboard },
    ],
  },
  {
    title: "Account",
    sections: [
      { id: "accounts", label: "Account", icon: UserRound },
      { id: "devices", label: "Dispositivi collegati", icon: RefreshCcwDot },
      { id: "privacy", label: "Privacy", icon: Shield },
    ],
  },
  {
    title: "Posta e calendario",
    sections: [
      { id: "inbox", label: "Posta in arrivo", icon: Inbox },
      { id: "compose", label: "Composizione", icon: PenLine },
      { id: "signatures", label: "Firme", icon: Signature },
      { id: "templates", label: "Modelli", icon: LayoutTemplate },
      { id: "calendar", label: "Calendario e contatti", icon: CalendarDays },
    ],
  },
  {
    title: "Intelligenza artificiale",
    sections: [
      { id: "ai", label: "AI", icon: Sparkles },
      { id: "agents", label: "Agenti (MCP)", icon: Bot },
    ],
  },
  {
    title: "Sistema",
    sections: [
      { id: "phone", label: "Specifiche del dispositivo", icon: MonitorSmartphone },
      { id: "updates", label: "Aggiornamenti", icon: RefreshCw },
      { id: "advanced", label: "Avanzate", icon: SlidersHorizontal },
      { id: "about", label: "Informazioni", icon: Info },
    ],
  },
];

export const SECTIONS = GROUPS.flatMap((g) => g.sections);

/** Why a section has nothing to offer here. */
export const NOT_HERE: Partial<Record<SectionId, string>> = isPhone
  ? {
      shortcuts:
        "Le scorciatoie da tastiera valgono sul computer. Sul telefono ci sono i gesti, che scegli nella sezione Gesti.",
      agents:
        "I programmi come Claude Code si collegano a Flymail dal computer. Sul telefono puoi dare comandi all'AI dal pulsante viola.",
    }
  : {};
