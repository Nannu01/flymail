/** What the AI found in a message, and how each kind of event looks. */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  BedDouble,
  BusFront,
  CalendarCheck2,
  Car,
  Clapperboard,
  Drama,
  GraduationCap,
  HeartPulse,
  Hourglass,
  Package,
  Plane,
  Presentation,
  Ship,
  TrainFront,
  Trophy,
  Users,
  Utensils,
  Wallet,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useRef } from "react";

import { calendarKeys } from "@/features/calendar/data";
import type { FoundKind_Serialize as Kind } from "@/lib/bindings";
import { useSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";

import { eventsKey, useAi } from "./data";

export const KINDS: Record<Kind, { label: string; icon: LucideIcon; hue: number }> = {
  train: { label: "Treno", icon: TrainFront, hue: 25 },
  flight: { label: "Volo", icon: Plane, hue: 235 },
  bus: { label: "Autobus", icon: BusFront, hue: 145 },
  ferry: { label: "Traghetto", icon: Ship, hue: 215 },
  car: { label: "Auto", icon: Car, hue: 260 },
  hotel: { label: "Soggiorno", icon: BedDouble, hue: 285 },
  restaurant: { label: "Ristorante", icon: Utensils, hue: 40 },
  parcel: { label: "Consegna", icon: Package, hue: 60 },
  show: { label: "Spettacolo", icon: Drama, hue: 330 },
  cinema: { label: "Cinema", icon: Clapperboard, hue: 300 },
  sport: { label: "Sport", icon: Trophy, hue: 90 },
  health: { label: "Salute", icon: HeartPulse, hue: 10 },
  meeting: { label: "Incontro", icon: Users, hue: 250 },
  exam: { label: "Esame", icon: GraduationCap, hue: 275 },
  lesson: { label: "Lezione", icon: Presentation, hue: 195 },
  deadline: { label: "Scadenza", icon: Hourglass, hue: 45 },
  payment: { label: "Pagamento", icon: Wallet, hue: 155 },
  other: { label: "Evento", icon: CalendarCheck2, hue: 255 },
};

/** Only for what may hold something: nothing appears in the others. */
export function useFound(messageId: number, enabled: boolean) {
  const client = useQueryClient();
  const ai = useAi();
  const { events: mode } = useSettings().ai;
  const key = eventsKey(messageId);
  const query = useQuery({
    queryKey: key,
    queryFn: () => api.ai.events(messageId),
    enabled: enabled && ai.shown,
    retry: false,
  });
  const look = useMutation({
    mutationFn: () => api.ai.findEvents(messageId),
    onSuccess: (data) => {
      client.setQueryData(key, data);
      void client.invalidateQueries({ queryKey: calendarKeys.all });
    },
  });
  // By itself, once, if the user chose so. The backend looks at one message at a time.
  const tried = useRef(false);
  const auto = ai.ready && mode !== "ask" && query.data?.likely === true;
  const { mutate } = look;
  useEffect(() => {
    if (!auto || tried.current) return;
    tried.current = true;
    mutate();
  }, [auto, mutate]);
  return { ai, findings: query.data, look, automatic: mode !== "ask" };
}
