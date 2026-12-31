/** The invitation in a message, ready to be answered (docs/UI_SPEC.md §5). */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  CalendarDays,
  CalendarPlus,
  CalendarX2,
  MapPin,
  Repeat,
  TriangleAlert,
} from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { useMail } from "@/features/mail/store";
import { personOf } from "@/features/mail/types";
import type { Answer, CommandError, Invite_Serialize } from "@/lib/bindings";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import {
  calendarKeys,
  invalidateCalendar,
  useCalendarActions,
  useCalendars,
  useDefaultCalendar,
} from "./data";
import { AnswerButtons } from "./event-popover";
import { useNow } from "./now";
import { ruleText } from "./rule";
import { useCalendar } from "./store";
import { conflictTime, daysOf, monthOnly, whenText } from "./time";

const TITLES: Record<Invite_Serialize["kind"], string> = {
  request: "Invito",
  publish: "Evento",
  cancel: "Evento annullato",
  reply: "Risposta all'invito",
};
const REPLIES: Record<Answer, string> = {
  accepted: "partecipa",
  tentative: "forse partecipa",
  declined: "non partecipa",
  needsAction: "non ha ancora risposto",
};
const SENT: Record<Answer, string> = {
  accepted: "Hai accettato l'invito",
  tentative: "Hai risposto «Forse»",
  declined: "Hai rifiutato l'invito",
  needsAction: "",
};

export function InviteCard({ messageId, accountId }: { messageId: number; accountId: number }) {
  const { data: invite } = useQuery({
    queryKey: calendarKeys.invite(messageId),
    queryFn: () => api.calendar.invite(messageId),
    retry: false,
  });
  return invite ? <Card invite={invite} messageId={messageId} accountId={accountId} /> : null;
}

function Card({
  invite,
  messageId,
  accountId,
}: {
  invite: Invite_Serialize;
  messageId: number;
  accountId: number;
}) {
  const client = useQueryClient();
  const { calendars } = useCalendars();
  const fallback = useDefaultCalendar();
  const actions = useCalendarActions();
  const [busy, setBusy] = useState(false);
  const { fields, kind, organizer } = invite;
  const now = useNow();
  const [day] = daysOf(fields.when);
  const past = fields.when.end < now && fields.recurrence.length === 0;
  const rule = ruleText(fields.recurrence, fields.when.start, fields.when.allDay);
  const from = organizer && personOf(organizer);
  // In a calendar of the account the message came to, if it has one.
  const target =
    calendars.find((c) => c.accountId === accountId && c.primary && !c.readOnly) ?? fallback;

  const attempt = async (work: () => Promise<unknown>, done: string) => {
    setBusy(true);
    try {
      await work();
      toast.success(done, { duration: 2500 });
    } catch (e) {
      toast.error("Non è riuscito", { description: (e as CommandError | undefined)?.message });
    }
    invalidateCalendar(client);
    setBusy(false);
  };
  const show = () => {
    useMail.getState().setSection("calendar");
    useCalendar.getState().setDay(day);
  };

  return (
    <section
      aria-label={TITLES[kind]}
      className="flex max-w-xl gap-4 rounded-xl border bg-island-raised p-4 text-sm"
    >
      <div
        aria-hidden
        className={cn(
          "flex h-14 w-13 shrink-0 flex-col overflow-hidden rounded-lg border text-center",
          kind === "cancel" && "opacity-50",
        )}
      >
        <span className="bg-primary text-[10px] leading-4 font-semibold text-primary-foreground uppercase">
          {monthOnly(day).slice(0, 3)}
        </span>
        <span className="flex flex-1 items-center justify-center font-display text-xl font-semibold tabular">
          {day.getDate()}
        </span>
      </div>
      <div className="flex min-w-0 flex-1 flex-col gap-2.5">
        <div>
          <p
            className={cn(
              "text-xs font-medium",
              kind === "cancel" ? "text-destructive" : "text-muted-foreground",
            )}
          >
            {TITLES[kind]}
          </p>
          <h3
            className={cn(
              "font-display text-base leading-snug font-semibold break-words select-text",
              kind === "cancel" && "line-through",
            )}
          >
            {fields.summary || "Senza titolo"}
          </h3>
          <p className="text-muted-foreground">{whenText(fields.when)}</p>
          {rule && (
            <p className="flex items-center gap-1.5 text-muted-foreground">
              <Repeat className="size-3.5 shrink-0" /> {rule}
            </p>
          )}
          {fields.location && (
            <p className="flex items-center gap-1.5 break-words text-muted-foreground select-text">
              <MapPin className="size-3.5 shrink-0" /> {fields.location}
            </p>
          )}
          {/* The address too: anyone can write any name in an invitation. */}
          {from && kind !== "reply" && (
            <p className="truncate text-xs text-muted-foreground select-text">
              Da {from.name} &lt;{from.email}&gt;
            </p>
          )}
        </div>
        {kind === "reply" &&
          fields.attendees.map((a) => (
            <p key={a.email}>
              <span className="font-medium">{personOf(a).name}</span> {REPLIES[a.answer]}.
            </p>
          ))}
        {invite.conflicts.length > 0 && kind === "request" && !past && (
          <p className="flex items-start gap-1.5 text-xs text-warning-text">
            <TriangleAlert className="mt-px size-3.5 shrink-0" />
            <span>
              Alla stessa ora hai{" "}
              {invite.conflicts
                .slice(0, 2)
                .map((c) => `«${c.summary || "Senza titolo"}» (${conflictTime(c, fields.when)})`)
                .join(" e ")}
              {invite.conflicts.length > 2 && ` e altri ${invite.conflicts.length - 2}`}.
            </span>
          </p>
        )}
        {kind === "request" && invite.myAnswer !== null && !past && (
          <AnswerButtons
            value={invite.myAnswer}
            disabled={busy}
            onAnswer={(a) =>
              void attempt(
                () => api.calendar.respondInvite(messageId, a, target?.id ?? null),
                SENT[a],
              )
            }
          />
        )}
        <div className="flex flex-wrap gap-2 empty:hidden">
          {invite.event !== null && kind !== "cancel" && (
            <Button size="sm" variant="ghost" onClick={show}>
              <CalendarDays /> Vedi nel calendario
            </Button>
          )}
          {invite.event === null &&
            (kind === "publish" || kind === "request") &&
            invite.myAnswer !== "declined" &&
            target && (
              <Button
                size="sm"
                variant="ghost"
                disabled={busy}
                onClick={() =>
                  void attempt(
                    () => api.calendar.addInvite(messageId, target.id),
                    `Aggiunto a ${target.name}`,
                  )
                }
              >
                <CalendarPlus /> Aggiungi al calendario
              </Button>
            )}
          {invite.event !== null && kind === "cancel" && (
            <Button
              size="sm"
              variant="outline"
              onClick={() =>
                void actions.remove({
                  id: invite.event!,
                  at: invite.eventAt,
                  summary: fields.summary,
                  guests: 0,
                })
              }
            >
              <CalendarX2 /> Togli dal calendario
            </Button>
          )}
        </div>
      </div>
    </section>
  );
}
