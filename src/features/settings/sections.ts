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
  RefreshCw,
  Settings2,
  Shield,
  Signature,
  SlidersHorizontal,
  UserRound,
  type LucideIcon,
} from "lucide-react";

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
  | "agents"
  | "updates"
  | "advanced"
  | "about";

export const SECTIONS: { id: SectionId; label: string; icon: LucideIcon }[] = [
  { id: "general", label: "Generale", icon: Settings2 },
  { id: "appearance", label: "Aspetto", icon: Palette },
  { id: "home", label: "Home", icon: House },
  { id: "accounts", label: "Account", icon: UserRound },
  { id: "devices", label: "Dispositivi", icon: MonitorSmartphone },
  { id: "inbox", label: "Posta in arrivo", icon: Inbox },
  { id: "gestures", label: "Gesti", icon: Hand },
  { id: "compose", label: "Composizione", icon: PenLine },
  { id: "signatures", label: "Firme", icon: Signature },
  { id: "templates", label: "Modelli", icon: LayoutTemplate },
  { id: "calendar", label: "Calendario e contatti", icon: CalendarDays },
  { id: "notifications", label: "Notifiche", icon: Bell },
  { id: "privacy", label: "Privacy", icon: Shield },
  { id: "shortcuts", label: "Scorciatoie", icon: Keyboard },
  { id: "agents", label: "Agenti (MCP)", icon: Bot },
  { id: "updates", label: "Aggiornamenti", icon: RefreshCw },
  { id: "advanced", label: "Avanzate", icon: SlidersHorizontal },
  { id: "about", label: "Informazioni", icon: Info },
];
