/** What the AI found in a message, and how each kind of event looks. */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlarmClock,
  Armchair,
  Banknote,
  Barcode,
  BedDouble,
  BusFront,
  CalendarCheck2,
  Car,
  Clapperboard,
  Coins,
  CreditCard,
  DoorOpen,
  Drama,
  GraduationCap,
  Hamburger,
  Hash,
  HeartPulse,
  Hospital,
  KeyRound,
  ListTodo,
  MapPin,
  MapPinned,
  Package,
  Plane,
  PlaneTakeoff,
  Presentation,
  QrCode,
  ReceiptEuro,
  ReceiptText,
  RectangleEllipsis,
  School,
  Ship,
  ShoppingBag,
  Ticket,
  TicketCheck,
  TrainFront,
  TrainTrack,
  Trophy,
  Users,
  Utensils,
  Video,
  Wallet,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useRef } from "react";

import { calendarKeys } from "@/features/calendar/data";
import type {
  FoundCounts_Serialize as FoundCounts,
  FoundEvent_Serialize as FoundEvent,
  FoundKind_Serialize as Kind,
} from "@/lib/bindings";
import { useSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";

import { eventsKey, kindsKey, useAi } from "./data";

export const KINDS: Record<
  Kind,
  { label: string; many: string; icon: LucideIcon; hue: number; bright?: true }
> = {
  train: { label: "Treno", many: "Treni", icon: TrainFront, hue: 25 },
  flight: { label: "Volo", many: "Aerei", icon: Plane, hue: 235 },
  bus: { label: "Autobus", many: "Autobus", icon: BusFront, hue: 145 },
  ferry: { label: "Traghetto", many: "Traghetti", icon: Ship, hue: 215 },
  car: { label: "Auto", many: "Auto", icon: Car, hue: 260 },
  hotel: { label: "Soggiorno", many: "Hotel", icon: BedDouble, hue: 285 },
  restaurant: { label: "Ristorante", many: "Ristoranti", icon: Utensils, hue: 40 },
  parcel: { label: "Consegna", many: "Pacchi", icon: Package, hue: 60 },
  delivery: { label: "Delivery", many: "Delivery", icon: Hamburger, hue: 97, bright: true },
  show: { label: "Spettacolo", many: "Concerti e spettacoli", icon: Drama, hue: 330 },
  cinema: { label: "Cinema", many: "Cinema", icon: Clapperboard, hue: 300 },
  sport: { label: "Sport", many: "Sport", icon: Trophy, hue: 125 },
  health: { label: "Salute", many: "Visite", icon: HeartPulse, hue: 10 },
  meeting: { label: "Incontro", many: "Incontri", icon: Users, hue: 250 },
  exam: { label: "Esame", many: "Esami", icon: GraduationCap, hue: 275 },
  lesson: { label: "Lezione", many: "Lezioni", icon: Presentation, hue: 195 },
  deadline: { label: "Scadenza", many: "Scadenze", icon: AlarmClock, hue: 28 },
  bill: { label: "Da pagare", many: "Da pagare", icon: Wallet, hue: 350 },
  payment: { label: "Pagamento", many: "Pagamenti", icon: ReceiptEuro, hue: 155 },
  task: { label: "Task", many: "Task", icon: ListTodo, hue: 265 },
  other: { label: "Evento", many: "Altri eventi", icon: CalendarCheck2, hue: 255 },
};

export type Group = {
  /** As the search calls it (`FOUND_GROUPS` in `search.rs`). */
  id: "todo" | "expenses" | "deliveries" | "tickets" | "bookings" | "plans";
  token: string;
  label: string;
  icon: LucideIcon;
  hue: number;
  kinds: Kind[];
};

/** The kinds as one thinks of them; what one looks for most, first. */
export const GROUPS: Group[] = [
  {
    id: "todo",
    token: "card:dafare",
    label: "Da fare",
    icon: ListTodo,
    hue: 265,
    kinds: ["task", "deadline"],
  },
  {
    id: "expenses",
    token: "card:spese",
    label: "Spese",
    icon: Coins,
    hue: 155,
    kinds: ["bill", "payment"],
  },
  {
    id: "deliveries",
    token: "card:consegne",
    label: "Consegne",
    icon: Package,
    hue: 60,
    kinds: ["parcel", "delivery"],
  },
  {
    id: "tickets",
    token: "card:biglietti",
    label: "Biglietti",
    icon: Ticket,
    hue: 330,
    kinds: ["train", "flight", "bus", "ferry", "show", "cinema", "sport"],
  },
  {
    id: "bookings",
    token: "card:prenotazioni",
    label: "Prenotazioni",
    icon: BedDouble,
    hue: 285,
    kinds: ["hotel", "restaurant", "car"],
  },
  {
    id: "plans",
    token: "card:impegni",
    label: "Impegni",
    icon: CalendarCheck2,
    hue: 235,
    kinds: ["exam", "lesson", "meeting", "health", "other"],
  },
];

/** The word of the search (`card:pagamento`), the same the backend knows (`search.rs`). */
export const kindToken = (kind: Kind) =>
  `card:${{ bill: "dapagare", parcel: "consegna", other: "evento" }[kind as string] ?? KINDS[kind].label.toLowerCase()}`;

export type Fact = { icon: LucideIcon; label: string; value: string; copy?: boolean };

const TICKETS: Kind[] = ["train", "flight", "bus", "ferry", "show", "cinema", "sport"];
const ONLINE = /meet|zoom|teams|webex|online|skype|https?:/i;

/** What one looks for at the station or at the door, each with the icon of what it is. */
export function factsOf(what: FoundEvent): Fact[] {
  const { kind } = what;
  const number: Partial<Record<Kind, [LucideIcon, string]>> = {
    train: [TrainTrack, "Treno"],
    flight: [PlaneTakeoff, "Volo"],
    bus: [BusFront, "Corsa"],
    parcel: [Barcode, "Ordine"],
    delivery: [ShoppingBag, "Ordine"],
    car: [RectangleEllipsis, "Targa"],
    bill: [ReceiptText, "Fattura"],
    payment: [ReceiptText, "Ricevuta"],
  };
  const seat: Partial<Record<Kind, [LucideIcon, string]>> = {
    hotel: [DoorOpen, "Stanza"],
    exam: [DoorOpen, "Aula"],
    lesson: [DoorOpen, "Aula"],
    meeting: [DoorOpen, "Sala"],
    health: [DoorOpen, "Stanza"],
  };
  const code: [LucideIcon, string] = TICKETS.includes(kind)
    ? [QrCode, "Prenotazione"]
    : kind === "hotel" || kind === "car"
      ? [KeyRound, "Prenotazione"]
      : [TicketCheck, "Codice"];
  const place: [LucideIcon, string] =
    what.place && ONLINE.test(what.place)
      ? [Video, "Dove"]
      : kind === "health"
        ? [Hospital, "Dove"]
        : kind === "exam" || kind === "lesson"
          ? [School, "Dove"]
          : kind === "hotel"
            ? [MapPinned, "Indirizzo"]
            : kind === "parcel" || kind === "delivery"
              ? [MapPin, "Consegna a"]
              : [MapPin, "Dove"];
  const all: [[LucideIcon, string], string | null, boolean?][] = [
    [[Banknote, kind === "payment" || kind === "bill" ? "Importo" : "Prezzo"], what.price],
    [[CreditCard, "Pagato con"], what.method],
    [place, what.place],
    [number[kind] ?? [TICKETS.includes(kind) ? Ticket : Hash, "Numero"], what.number, true],
    [code, what.code, true],
    [seat[kind] ?? [Armchair, "Posto"], what.seat],
  ];
  return all.flatMap(([[icon, label], value, copy]) =>
    value ? [{ icon, label, value, copy }] : [],
  );
}

const NONE: FoundCounts = { kinds: [], groups: [] };

/** In how many conversations there is each kind and each group. */
export function useKinds() {
  return useQuery({ queryKey: kindsKey, queryFn: api.ai.kinds }).data ?? NONE;
}

/** Only for what may hold something: nothing appears in the others. */
export function useFound(messageId: number, enabled: boolean) {
  const client = useQueryClient();
  const ai = useAi();
  const { events: mode, buttons } = useSettings().ai;
  const key = eventsKey(messageId);
  const query = useQuery({
    queryKey: key,
    queryFn: () => api.ai.events(messageId),
    // Also on a phone without a model: another device may have read it.
    enabled: enabled && buttons,
    retry: false,
  });
  const look = useMutation({
    mutationFn: () => api.ai.findEvents(messageId),
    onSuccess: (data) => {
      client.setQueryData(key, data);
      void client.invalidateQueries({ queryKey: kindsKey });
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
