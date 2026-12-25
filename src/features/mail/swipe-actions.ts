/** The actions a swipe can run: names, icons, colors (docs/UI_SPEC.md §4.3). */
import {
  AlarmClock,
  Archive,
  FolderInput,
  Layers,
  MailOpen,
  OctagonAlert,
  Star,
  Tag,
  Trash2,
  type LucideIcon,
} from "lucide-react";

import type { SwipeAction } from "@/lib/bindings";
import type { Gestures } from "@/lib/settings-model";

import type { SwipeStage } from "./swipe";

export const SWIPE_INFO: Record<
  SwipeAction,
  { label: string; icon: LucideIcon | null; color: string }
> = {
  none: { label: "Nessuna", icon: null, color: "var(--muted-foreground)" },
  toggleRead: { label: "Letto / non letto", icon: MailOpen, color: "var(--primary)" },
  archive: { label: "Archivia", icon: Archive, color: "var(--success)" },
  trash: { label: "Cestina", icon: Trash2, color: "var(--destructive)" },
  toggleStar: { label: "Speciale", icon: Star, color: "var(--warning)" },
  move: { label: "Sposta in…", icon: FolderInput, color: "var(--organize)" },
  label: { label: "Etichetta…", icon: Tag, color: "var(--organize)" },
  snooze: { label: "Ricorda dopo…", icon: AlarmClock, color: "var(--later)" },
  spam: { label: "Spam", icon: OctagonAlert, color: "var(--destructive)" },
  category: { label: "Cambia categoria…", icon: Layers, color: "var(--primary)" },
};

/** The action of a side; a slot set to "none" leaves the row where it is. */
export function actionFor(g: Gestures, right: boolean, stage: SwipeStage): SwipeAction {
  if (stage === "none") return "none";
  if (right) return stage === "long" ? g.rightLong : g.rightShort;
  return stage === "long" ? g.leftLong : g.leftShort;
}
