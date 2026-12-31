/**
 * Events found in a message (docs/UI_SPEC.md §5): each kind is shown for what it is, a ticket
 * with its two ends, a delivery with its day, an appointment with its place.
 */
import { useQueryClient } from "@tanstack/react-query";
import {
  Armchair,
  Building2,
  CalendarCheck2,
  CalendarPlus,
  CalendarSearch,
  Check,
  Copy,
  CreditCard,
  Hash,
  Info,
  MapPin,
  Pencil,
  Ticket,
  X,
  type LucideIcon,
} from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useState } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { calendarKeys, useDefaultCalendar } from "@/features/calendar/data";
import { useNow } from "@/features/calendar/now";
import { useCalendar } from "@/features/calendar/store";
import {
  addDays,
  capital,
  daysBetween,
  daysOf,
  dayText,
  monthOnly,
  timeText,
  type Span,
} from "@/features/calendar/time";
import { useMail } from "@/features/mail/store";
import type {
  FoundEvent_Serialize as FoundEvent,
  FoundKind_Serialize as Kind,
  Found_Serialize as Found,
} from "@/lib/bindings";
import { useUpdateSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { eventsKey } from "./data";
import { KINDS, type useFound } from "./found-data";
import { Problem, Thinking } from "./gate";
import { openRef } from "./open";
import { AiBox, AiButton, AiPill, AiTool } from "./spark";

export function FoundEvents({
  messageId,
  found: { ai, findings, look, automatic },
}: {
  messageId: number;
  found: ReturnType<typeof useFound>;
}) {
  const [closed, setClosed] = useState(false);
  const items = (findings?.items ?? [])
    .map((f, which) => ({ f, which }))
    .filter(({ f }) => f.state !== "dismissed");
  if (look.isPending)
    return (
      <Appear>
        <AiBox title="Cerco biglietti, consegne e appuntamenti" icon={CalendarSearch} busy>
          <Thinking label="Cerco eventi nel messaggio" />
        </AiBox>
      </Appear>
    );
  // Nobody asked: silence is better than an error.
  if (look.isError && !automatic)
    return (
      <Appear>
        <AiBox title="Eventi nel messaggio" icon={CalendarSearch}>
          <Problem error={look.error} ai={ai} onRetry={() => look.mutate()} />
        </AiBox>
      </Appear>
    );
  if (items.length === 0)
    return look.isSuccess && !automatic && !closed && (findings?.items.length ?? 0) === 0 ? (
      <Appear>
        <AiBox
          title="Nessun evento in questo messaggio"
          icon={CalendarSearch}
          tools={<AiTool label="Chiudi" icon={X} onClick={() => setClosed(true)} />}
        />
      </Appear>
    ) : null;
  return (
    <div className="ml-[52px] flex min-w-0 flex-col gap-3 phone:ml-0">
      <AnimatePresence initial={!findings?.looked || look.isSuccess}>
        {items.map(({ f, which }, i) => (
          <motion.div
            key={which}
            layout
            initial={{ opacity: 0, y: 14, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, scale: 0.96, transition: { duration: 0.16 } }}
            transition={{ type: "spring", duration: 0.5, bounce: 0.22, delay: i * 0.08 }}
          >
            <Card found={f} which={which} messageId={messageId} />
          </motion.div>
        ))}
      </AnimatePresence>
      {look.isSuccess && !automatic && <Always />}
    </div>
  );
}

/** The user has just looked for them by hand: it could have been done already. */
function Always() {
  const { setAi } = useUpdateSettings();
  return (
    <div className="ai-soft flex max-w-xl flex-wrap items-center gap-x-3 gap-y-2 rounded-2xl px-4 py-2.5 text-sm">
      <span className="mr-auto min-w-0">Vuoi trovarli già pronti in ogni nuova mail?</span>
      <span className="flex flex-wrap gap-1.5">
        <AiPill icon={CalendarSearch} onClick={() => setAi({ events: "suggest" })}>
          Sì, proponimeli
        </AiPill>
        <AiPill icon={CalendarCheck2} onClick={() => setAi({ events: "add" })}>
          Sì, e aggiungili da sola
        </AiPill>
      </span>
    </div>
  );
}

function Appear({ children }: { children: React.ReactNode }) {
  return (
    <motion.div
      initial={{ opacity: 0, y: -8 }}
      animate={{ opacity: 1, y: 0 }}
      className="ml-[52px] min-w-0 phone:ml-0"
    >
      {children}
    </motion.div>
  );
}

function Card({ found: f, which, messageId }: { found: Found; which: number; messageId: number }) {
  const client = useQueryClient();
  const calendar = useDefaultCalendar();
  const now = useNow();
  const [busy, setBusy] = useState(false);
  const { label, icon: Icon, hue } = KINDS[f.what.kind];
  const added = f.state === "added";
  const past = f.when.end < now;
  const refresh = () =>
    Promise.all([
      client.invalidateQueries({ queryKey: eventsKey(messageId) }),
      client.invalidateQueries({ queryKey: calendarKeys.all }),
    ]);
  const act = async (work: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await work();
      await refresh();
    } catch {
      toast.error("Non è riuscito. Riprova.");
    }
    setBusy(false);
  };
  const edit = async () => {
    const fields = await api.ai.eventFields(messageId, which);
    if (!calendar) return;
    const { start, end, allDay } = fields.when;
    useMail.getState().setSection("calendar");
    useCalendar.getState().setDay(daysOf(fields.when)[0]);
    useCalendar.getState().startNew({
      start,
      end,
      allDay,
      copy: { fields, calendar: calendar.id },
    });
  };

  return (
    <section
      aria-label={`${label}: ${f.what.title ?? ""}`}
      style={{ "--kind": hue } as React.CSSProperties}
      className="found-card relative max-w-xl overflow-hidden rounded-2xl border text-sm shadow-[0_16px_34px_-24px_oklch(0.4_0.12_var(--kind)/0.7)]"
    >
      {/* The kind, large and faint, as on a real ticket. */}
      <Icon
        aria-hidden
        strokeWidth={1}
        className="pointer-events-none absolute -right-5 -bottom-7 size-36 text-[oklch(0.6_0.15_var(--kind)/0.13)]"
      />
      <header className="relative flex items-center gap-2.5 px-4 pt-3.5">
        <span className="found-badge flex size-9 shrink-0 items-center justify-center rounded-xl text-white">
          <Icon className="size-5" strokeWidth={2} />
        </span>
        <div className="min-w-0 flex-1">
          <p className="flex items-center gap-1 text-2xs font-semibold tracking-wide text-[oklch(0.5_0.14_var(--kind))] uppercase dark:text-[oklch(0.8_0.11_var(--kind))]">
            {label}
            {f.what.company && <span className="truncate font-medium">· {f.what.company}</span>}
          </p>
          <h3 className="truncate font-display text-base leading-snug font-semibold select-text">
            {f.what.title}
          </h3>
        </div>
        {!added && (
          <Button
            variant="ghost"
            size="icon-xs"
            className="-mt-3 -mr-1.5 self-start text-muted-foreground"
            aria-label="Non mi serve"
            title="Non mi serve"
            disabled={busy}
            onClick={() => void act(() => api.ai.dismissEvent(messageId, which, true))}
          >
            <X />
          </Button>
        )}
      </header>

      <div className="relative px-4 py-3">
        {f.what.from && f.what.to ? (
          <Journey what={f.what} when={f.when} icon={Icon} />
        ) : f.what.kind === "hotel" ? (
          <Stay when={f.when} />
        ) : (
          <Day what={f.what} when={f.when} />
        )}
      </div>

      <Facts what={f.what} />

      <footer className="found-foot relative flex flex-wrap items-center gap-1.5 border-t border-dashed px-3 py-2.5">
        {added ? (
          <>
            <motion.span
              initial={{ scale: 0.8, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
              transition={{ type: "spring", duration: 0.45, bounce: 0.4 }}
              className="mr-auto flex items-center gap-1.5 pl-1 font-medium text-success"
            >
              <Check className="size-4" strokeWidth={2.75} /> Nel calendario
            </motion.span>
            {f.event !== null && (
              <Button
                size="sm"
                variant="ghost"
                onClick={() => void openRef({ kind: "event", id: f.event!, at: null })}
              >
                <CalendarCheck2 /> Vedi
              </Button>
            )}
          </>
        ) : (
          <>
            <AiButton
              size="sm"
              busy={busy}
              disabled={busy || !calendar}
              onClick={() =>
                void act(() => api.ai.addEvent(messageId, which, calendar?.id ?? null))
              }
            >
              <CalendarPlus /> Aggiungi al calendario
            </AiButton>
            <Button
              size="sm"
              variant="ghost"
              disabled={busy || !calendar}
              onClick={() => void edit()}
            >
              <Pencil /> Modifica prima
            </Button>
            {past && <span className="text-xs text-muted-foreground">È già passato</span>}
          </>
        )}
      </footer>
    </section>
  );
}

/** From here to there, with the time it takes in between. */
function Journey({ what, when, icon: Icon }: { what: FoundEvent; when: Span; icon: LucideIcon }) {
  const minutes = Math.round((when.end - when.start) / 60_000);
  const known = !when.allDay && what.end !== null;
  const [first, last] = daysOf(when);
  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex items-center gap-3">
        <End time={when.allDay ? null : timeText(when.start)} place={what.from!} />
        <div className="relative flex h-9 min-w-14 flex-1 items-center" aria-hidden>
          <span className="found-line h-0 w-full border-t-2 border-dashed" />
          <span className="absolute left-0 size-2 rounded-full border-2 border-[oklch(0.6_0.16_var(--kind))] bg-island" />
          <span className="absolute right-0 size-2 rounded-full bg-[oklch(0.6_0.16_var(--kind))]" />
          <motion.span
            className="absolute flex size-7 items-center justify-center rounded-full bg-island text-[oklch(0.55_0.17_var(--kind))] shadow-island dark:text-[oklch(0.8_0.12_var(--kind))]"
            initial={{ left: "0%", x: "0%" }}
            animate={{ left: "50%", x: "-50%" }}
            transition={{ duration: 0.9, ease: [0.22, 1, 0.36, 1], delay: 0.15 }}
          >
            <Icon className="size-4" strokeWidth={2} />
          </motion.span>
        </div>
        <End time={known ? timeText(when.end) : null} place={what.to!} right />
      </div>
      <p className="text-xs text-muted-foreground">
        {dayText(first)}
        {last > first && !when.allDay && `, arrivo ${dayText(last).toLowerCase()}`}
        {known &&
          ` · ${minutes >= 60 ? `${Math.floor(minutes / 60)} h ` : ""}${minutes % 60 ? `${minutes % 60} min` : ""}`}
      </p>
    </div>
  );
}

function End({
  time,
  place,
  right = false,
}: {
  time: string | null;
  place: string;
  right?: boolean;
}) {
  return (
    <div className={cn("max-w-[38%] min-w-0 select-text", right && "text-right")}>
      {time && (
        <p className="font-display text-xl leading-6 font-semibold tracking-tight tabular">
          {time}
        </p>
      )}
      <p className="text-xs leading-4 break-words text-muted-foreground">{place}</p>
    </div>
  );
}

/** Arrival and departure, and the nights. */
function Stay({ when }: { when: Span }) {
  const [first, last] = daysOf(when);
  const nights = daysBetween(first, last);
  return (
    <div className="flex items-center gap-3">
      <Tile day={first} />
      <div className="min-w-0 flex-1">
        <p className="text-2xs text-muted-foreground uppercase">Arrivo</p>
        <p className="truncate font-medium">{dayText(first)}</p>
      </div>
      {nights > 0 && (
        <>
          <span className="rounded-full bg-[oklch(0.6_0.15_var(--kind)/0.14)] px-2 py-0.5 text-xs font-medium whitespace-nowrap">
            {nights} {nights === 1 ? "notte" : "notti"}
          </span>
          <div className="min-w-0 flex-1 text-right">
            <p className="text-2xs text-muted-foreground uppercase">Partenza</p>
            <p className="truncate font-medium">{dayText(last)}</p>
          </div>
          <Tile day={last} />
        </>
      )}
    </div>
  );
}

function Day({ what, when }: { what: FoundEvent; when: Span }) {
  const [first, last] = daysOf(when);
  const soon = daysBetween(addDays(new Date(new Date().setHours(0, 0, 0, 0)), 0), first);
  const words =
    what.kind === "parcel"
      ? "In arrivo"
      : what.kind === "deadline" || what.kind === "payment"
        ? "Entro"
        : null;
  return (
    <div className="flex items-center gap-3">
      <Tile day={first} />
      <div className="min-w-0 flex-1">
        <p className="font-medium select-text">
          {words && <span className="text-muted-foreground">{words} </span>}
          {words ? dayText(first).toLowerCase() : dayText(first)}
          {last > first && ` – ${dayText(last).toLowerCase()}`}
        </p>
        {!when.allDay && (
          <p className="text-muted-foreground tabular">
            {what.end
              ? `${timeText(when.start)}–${timeText(when.end)}`
              : `Ore ${timeText(when.start)}`}
          </p>
        )}
        {what.place && (
          <p className="flex items-start gap-1 text-xs break-words text-muted-foreground select-text">
            <MapPin className="mt-px size-3.5 shrink-0" /> {what.place}
          </p>
        )}
      </div>
      {soon > 1 && soon < 60 && (
        <span className="shrink-0 rounded-full bg-[oklch(0.6_0.15_var(--kind)/0.14)] px-2 py-0.5 text-xs font-medium">
          Tra {soon} giorni
        </span>
      )}
    </div>
  );
}

function Tile({ day }: { day: Date }) {
  return (
    <span
      aria-hidden
      className="flex h-12 w-11 shrink-0 flex-col overflow-hidden rounded-lg border bg-island text-center"
    >
      <span className="bg-[oklch(0.58_0.17_var(--kind))] text-[10px] leading-4 font-semibold text-white uppercase">
        {monthOnly(day).slice(0, 3)}
      </span>
      <span className="flex flex-1 items-center justify-center font-display text-lg font-semibold tabular">
        {day.getDate()}
      </span>
    </span>
  );
}

/** The things one looks for at the station: numbers, seats, codes. */
function Facts({ what }: { what: FoundEvent }) {
  const number = { train: "Treno", flight: "Volo", parcel: "Ordine", car: "Targa" } as Partial<
    Record<Kind, string>
  >;
  const facts: { icon: LucideIcon; label: string; value: string | null; copy?: boolean }[] = [
    { icon: Hash, label: number[what.kind] ?? "Numero", value: what.number },
    { icon: Ticket, label: "Codice", value: what.code, copy: true },
    { icon: Armchair, label: "Posto", value: what.seat },
    { icon: CreditCard, label: "Importo", value: what.price },
    {
      icon: Building2,
      label: "Dove",
      // The others say it next to the time.
      value: what.kind === "hotel" || (what.from && what.to) ? what.place : null,
    },
  ];
  const shown = facts.filter((f) => f.value);
  if (shown.length === 0 && !what.note) return null;
  return (
    <div className="relative flex flex-col gap-2 px-4 pb-3">
      {shown.length > 0 && (
        <dl className="flex flex-wrap gap-1.5">
          {shown.map(({ icon: Icon, label, value, copy }) => (
            <div
              key={label}
              className="flex max-w-full items-center gap-1.5 rounded-lg bg-island/70 py-1 pr-2 pl-1.5 ring-1 ring-border/70"
            >
              <Icon className="size-3.5 shrink-0 text-muted-foreground" strokeWidth={1.9} />
              <dt className="text-2xs text-muted-foreground">{label}</dt>
              <dd className="truncate text-xs font-semibold select-text">{value}</dd>
              {copy && (
                <button
                  type="button"
                  aria-label={`Copia: ${label.toLowerCase()}`}
                  title="Copia"
                  className="-mr-0.5 rounded p-0.5 text-muted-foreground hover:bg-hover hover:text-foreground"
                  onClick={() =>
                    void navigator.clipboard.writeText(value!).then(() => toast("Codice copiato"))
                  }
                >
                  <Copy className="size-3" />
                </button>
              )}
            </div>
          ))}
        </dl>
      )}
      {what.note && (
        <p className="flex items-start gap-1.5 text-xs text-muted-foreground select-text">
          <Info className="mt-px size-3.5 shrink-0" /> {capital(what.note)}
        </p>
      )}
    </div>
  );
}
