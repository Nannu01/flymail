/**
 * Events found in a message (docs/UI_SPEC.md §5): each kind is shown for what it is, a ticket
 * with its two ends, a delivery with its day, an appointment with its place.
 */
import { useQueryClient } from "@tanstack/react-query";
import {
  BadgeCheck,
  CalendarCheck2,
  CalendarPlus,
  CalendarSearch,
  CalendarX2,
  Check,
  ChevronDown,
  CircleCheckBig,
  Clock,
  Copy,
  History,
  PackageCheck,
  PackageSearch,
  Pencil,
  Receipt,
  StickyNote,
  Store,
  Timer,
  Undo2,
  X,
  type LucideIcon,
} from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useState } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { calendarKeys, useDefaultCalendar } from "@/features/calendar/data";
import { useNow } from "@/features/calendar/now";
import { useCalendar } from "@/features/calendar/store";
import {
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
  FoundState,
  Found_Serialize as Found,
} from "@/lib/bindings";
import { useUpdateSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { eventsKey } from "./data";
import { factsOf, GROUPS, kindsKey, KINDS, type useFound } from "./found-data";
import { KindBadge } from "./kind-badge";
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
        <AiBox title="Cerco impegni, pagamenti e cose da fare" icon={CalendarSearch} busy>
          <Thinking label="Cerco eventi nel messaggio" />
        </AiBox>
      </Appear>
    );
  // Nobody asked: silence is better than an error.
  if (look.isError && !automatic)
    return (
      <Appear>
        <AiBox title="Che cosa c'è nel messaggio" icon={CalendarSearch}>
          <Problem error={look.error} ai={ai} onRetry={() => look.mutate()} />
        </AiBox>
      </Appear>
    );
  if (items.length === 0)
    return look.isSuccess && !automatic && !closed && (findings?.items.length ?? 0) === 0 ? (
      <Appear>
        <AiBox
          title="Non c'è niente da segnare in questo messaggio"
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
    <div className="ai-soft flex flex-wrap items-center gap-x-3 gap-y-2 rounded-2xl px-4 py-2.5 text-sm">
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

/** The user knows better than the AI what it is; the next ones like it are read accordingly. */
function KindMenu({ kind, onChange }: { kind: Kind; onChange: (kind: Kind) => void }) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <button
          type="button"
          aria-label={`Tipo: ${KINDS[kind].label}. Cambia`}
          title="Non è giusto? Cambia tipo"
          className="flex h-6 shrink-0 items-center gap-1 rounded-full bg-[oklch(0.6_0.15_var(--kind)/0.14)] pr-1.5 pl-2.5 text-2xs font-semibold tracking-wide text-[oklch(0.45_0.14_var(--kind))] uppercase transition-colors outline-none hover:bg-[oklch(0.6_0.15_var(--kind)/0.24)] focus-visible:ring-2 focus-visible:ring-[oklch(0.6_0.15_var(--kind)/0.5)] dark:text-[oklch(0.85_0.1_var(--kind))] phone:h-8 phone:pl-3"
        >
          {KINDS[kind].label} <ChevronDown className="size-3.5" />
        </button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="start"
        className="w-80 max-w-[calc(100vw-1.5rem)] rounded-2xl p-1.5"
      >
        <DropdownMenuLabel className="px-2.5 pt-2 pb-2">
          <span className="block text-sm font-semibold">Che cos'è davvero?</span>
          <span className="block text-xs font-normal text-muted-foreground">
            L'AI se ne ricorda per le mail simili.
          </span>
        </DropdownMenuLabel>
        <div className="flex max-h-[min(26rem,var(--radix-dropdown-menu-content-available-height,26rem))] flex-col overflow-y-auto">
          {GROUPS.map((g) => (
            <DropdownMenuGroup key={g.id} aria-label={g.label}>
              <p className="px-2.5 pt-2 pb-1 text-2xs font-medium text-muted-foreground">
                {g.label}
              </p>
              <div className="grid grid-cols-2 gap-0.5">
                {g.kinds.map((k) => (
                  <DropdownMenuItem
                    key={k}
                    onSelect={() => onChange(k)}
                    className={cn("gap-2.5 rounded-xl px-2 py-1.5", k === kind && "bg-selection")}
                  >
                    <KindBadge kind={k} />
                    <span className="min-w-0 flex-1 truncate">{KINDS[k].label}</span>
                    {k === kind && <Check className="size-4" strokeWidth={2.6} />}
                  </DropdownMenuItem>
                ))}
              </div>
            </DropdownMenuGroup>
          ))}
        </div>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

function Card({ found: f, which, messageId }: { found: Found; which: number; messageId: number }) {
  const client = useQueryClient();
  const calendar = useDefaultCalendar();
  const now = useNow();
  const [busy, setBusy] = useState(false);
  const { kind } = f.what;
  const { label, icon: Icon, hue, bright } = KINDS[kind];
  const added = f.state === "added";
  const done = f.state === "done";
  // Nothing to do about it any more: paid, or delivered.
  const over = f.what.done || kind === "payment";
  const past = f.when !== null && f.when.end < now;
  const todo = (kind === "task" || kind === "deadline" || kind === "bill") && !over;
  const refresh = () =>
    Promise.all([
      client.invalidateQueries({ queryKey: eventsKey(messageId) }),
      client.invalidateQueries({ queryKey: kindsKey }),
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
  const mark = (state: FoundState) => void act(() => api.ai.markFound(messageId, which, state));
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
      data-bright={bright}
      style={{ "--kind": hue } as React.CSSProperties}
      className="found-card relative overflow-hidden rounded-2xl border text-sm shadow-[0_16px_34px_-24px_oklch(0.4_0.12_var(--kind)/0.7)] transition-colors duration-300"
    >
      {/* The kind, large and faint, as on a real ticket. */}
      <Icon
        aria-hidden
        strokeWidth={1}
        className="pointer-events-none absolute -right-5 -bottom-7 size-40 text-[oklch(0.6_0.15_var(--kind)/0.12)]"
      />
      <header className="relative flex items-center gap-3 px-4 pt-3.5">
        <motion.span
          key={kind}
          initial={{ scale: 0.7, rotate: -8 }}
          animate={{ scale: 1, rotate: 0 }}
          transition={{ type: "spring", duration: 0.45, bounce: 0.4 }}
          data-bright={bright}
          className={cn(
            "found-badge flex size-11 shrink-0 items-center justify-center rounded-2xl shadow-[0_8px_18px_-8px_oklch(0.5_0.17_var(--kind))]",
            !bright && "text-white",
          )}
        >
          <Icon className="size-5.5" strokeWidth={2} />
        </motion.span>
        <div className="min-w-0 flex-1">
          <div className="flex min-w-0 items-center gap-2">
            <KindMenu
              kind={kind}
              onChange={(k) => k !== kind && void act(() => api.ai.changeKind(messageId, which, k))}
            />
            {f.what.company && (
              <span className="flex min-w-0 items-center gap-1 text-xs text-muted-foreground">
                <Store className="size-3.5 shrink-0" strokeWidth={1.9} />
                <span className="truncate">{f.what.company}</span>
              </span>
            )}
          </div>
          <h3
            className={cn(
              "mt-0.5 line-clamp-2 font-display text-base leading-snug font-semibold select-text",
              done && "text-muted-foreground line-through decoration-1",
            )}
          >
            {f.what.title}
          </h3>
        </div>
        {!added && !done && (
          <Button
            variant="ghost"
            size="icon-xs"
            className="-mt-1 -mr-1.5 self-start text-muted-foreground"
            aria-label="Non mi serve"
            title="Non mi serve"
            disabled={busy}
            onClick={() => mark("dismissed")}
          >
            <X />
          </Button>
        )}
      </header>

      {!done && (
        <>
          <div className="relative px-4 py-3">
            {f.when === null ? (
              <NoDay what={f.what} />
            ) : f.what.from && f.what.to ? (
              <Journey what={f.what} when={f.when} icon={Icon} />
            ) : kind === "hotel" ? (
              <Stay when={f.when} />
            ) : (
              <Day what={f.what} when={f.when} />
            )}
          </div>
          <Facts what={f.what} />
        </>
      )}

      <footer
        className={cn(
          "found-foot relative flex flex-wrap items-center gap-1.5 border-t border-dashed px-3 py-2.5",
          done && "mt-3",
        )}
      >
        {added || done ? (
          <>
            <motion.span
              initial={{ scale: 0.8, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
              transition={{ type: "spring", duration: 0.45, bounce: 0.4 }}
              className="mr-auto flex items-center gap-1.5 pl-1 font-medium text-success"
            >
              {done ? (
                <CircleCheckBig className="size-4.5" strokeWidth={2.2} />
              ) : (
                <CalendarCheck2 className="size-4.5" strokeWidth={2.2} />
              )}
              {done ? (kind === "payment" ? "Pagato" : "Fatto") : "Nel calendario"}
            </motion.span>
            {done && (
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => mark("proposed")}>
                <Undo2 /> Riapri
              </Button>
            )}
            {added && todo && (
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => mark("done")}>
                <CircleCheckBig /> {kind === "bill" ? "Segna come pagato" : "Fatto"}
              </Button>
            )}
            {f.event !== null && (
              <Button
                size="sm"
                variant="ghost"
                onClick={() => void openRef({ kind: "event", id: f.event!, at: null })}
              >
                <CalendarSearch /> Vedi
              </Button>
            )}
          </>
        ) : (
          <>
            {f.when !== null && !over && (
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
            )}
            {todo && (
              <Button
                size="sm"
                variant="outline"
                className="rounded-full bg-island/70 text-success hover:text-success"
                disabled={busy}
                onClick={() => mark("done")}
              >
                <CircleCheckBig /> {kind === "bill" ? "Segna come pagato" : "Fatto"}
              </Button>
            )}
            <Button
              size="sm"
              variant="ghost"
              disabled={busy || !calendar}
              onClick={() => void edit()}
            >
              {f.when === null || over ? <CalendarPlus /> : <Pencil />}
              {f.when === null
                ? "Scegli un giorno"
                : over
                  ? "Metti in calendario"
                  : "Modifica prima"}
            </Button>
            {past && !over && (
              <span className="flex items-center gap-1 text-xs text-muted-foreground">
                <History className="size-3.5" /> È già passato
              </span>
            )}
          </>
        )}
      </footer>
    </section>
  );
}

/** Nobody said when: what is known all the same. */
function NoDay({ what }: { what: FoundEvent }) {
  const [Icon, title, text]: [LucideIcon, string, string] = what.done
    ? what.kind === "parcel"
      ? [PackageCheck, "Consegnato", "Non c'è altro da fare."]
      : [BadgeCheck, what.kind === "payment" ? "Pagato" : "Concluso", "Non c'è altro da fare."]
    : what.kind === "parcel"
      ? [PackageSearch, "In preparazione", "La data di consegna non c'è ancora."]
      : what.kind === "bill"
        ? [Receipt, "Da pagare", "La mail non dice entro quando."]
        : [CalendarX2, "Senza scadenza", "La mail non dice entro quando."];
  return (
    <div className="flex items-center gap-3">
      <span className="flex size-12 shrink-0 items-center justify-center rounded-lg border bg-island text-[oklch(0.55_0.16_var(--kind))] dark:text-[oklch(0.8_0.12_var(--kind))]">
        <Icon className="size-6" strokeWidth={1.7} />
      </span>
      <div className="min-w-0">
        <p className="font-medium">{title}</p>
        <p className="text-xs text-muted-foreground">{text}</p>
      </div>
    </div>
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
  const soon = daysBetween(new Date(new Date().setHours(0, 0, 0, 0)), first);
  const due = what.kind === "deadline" || what.kind === "bill" || what.kind === "task";
  const words = what.done
    ? { payment: "Pagato", parcel: "Consegnato", delivery: "Consegnato" }[what.kind as string]
    : what.kind === "parcel" || what.kind === "delivery"
      ? "In arrivo"
      : due
        ? "Entro"
        : null;
  return (
    <div className="flex items-center gap-3">
      <Tile day={first} />
      <div className="min-w-0 flex-1">
        <p className="text-[15px] font-medium select-text">
          {words && <span className="text-muted-foreground">{words} </span>}
          {words ? dayText(first).toLowerCase() : dayText(first)}
          {last > first && ` – ${dayText(last).toLowerCase()}`}
        </p>
        {!when.allDay && (
          <p className="flex items-center gap-1 text-muted-foreground tabular">
            <Clock className="size-3.5 shrink-0" />
            {what.end && !due
              ? `${timeText(when.start)}–${timeText(when.end)}`
              : `Ore ${timeText(when.start)}`}
          </p>
        )}
      </div>
      {what.done ? (
        <BadgeCheck className="size-7 shrink-0 text-success" strokeWidth={1.8} />
      ) : (
        soon >= 0 &&
        soon < 60 && (
          <span
            className={cn(
              "flex shrink-0 items-center gap-1 rounded-full bg-[oklch(0.6_0.15_var(--kind)/0.14)] px-2 py-0.5 text-xs font-medium",
              due && soon <= 2 && "bg-destructive/12 text-destructive",
            )}
          >
            <Timer className="size-3.5" />
            {soon === 0 ? "Oggi" : soon === 1 ? "Domani" : `Tra ${soon} giorni`}
          </span>
        )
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

function Facts({ what }: { what: FoundEvent }) {
  const facts = factsOf(what);
  if (facts.length === 0 && !what.note) return null;
  return (
    <div className="relative flex flex-col gap-2 px-4 pb-3.5">
      {facts.length > 0 && (
        <dl
          className={cn(
            "grid gap-1.5",
            facts.length === 4
              ? "grid-cols-2"
              : "grid-cols-[repeat(auto-fit,minmax(min(100%,8.5rem),1fr))]",
          )}
        >
          {facts.map(({ icon: Icon, label, value, copy }) => (
            <div
              key={label}
              className="group/fact flex min-w-0 items-center gap-2.5 rounded-xl bg-island/75 py-1.5 pr-2 pl-1.5 ring-1 ring-border/70"
            >
              <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-[oklch(0.6_0.15_var(--kind)/0.14)] text-[oklch(0.5_0.16_var(--kind))] dark:text-[oklch(0.82_0.11_var(--kind))]">
                <Icon className="size-4.5" strokeWidth={1.9} />
              </span>
              <div className="min-w-0 flex-1">
                <dt className="text-2xs leading-3.5 text-muted-foreground">{label}</dt>
                <dd className="text-[13px] leading-4.5 font-semibold break-words select-text">
                  {value}
                </dd>
              </div>
              {copy && (
                <button
                  type="button"
                  aria-label={`Copia: ${label.toLowerCase()}`}
                  title="Copia"
                  className="shrink-0 rounded-md p-1 text-muted-foreground opacity-0 transition-opacity group-hover/fact:opacity-100 hover:bg-hover hover:text-foreground focus-visible:opacity-100 phone:opacity-100"
                  onClick={() =>
                    void navigator.clipboard.writeText(value).then(() => toast(`${label}: copiato`))
                  }
                >
                  <Copy className="size-3.5" />
                </button>
              )}
            </div>
          ))}
        </dl>
      )}
      {what.note && (
        <p className="flex items-start gap-2 px-1 text-xs text-muted-foreground select-text">
          <StickyNote className="mt-px size-3.5 shrink-0 text-[oklch(0.55_0.15_var(--kind))]" />{" "}
          {capital(what.note)}
        </p>
      )}
    </div>
  );
}
