/** Details of an event next to it, with the answer to the invitation (docs/UI_SPEC.md §10). */
import {
  AlignLeft,
  Bell,
  CalendarDays,
  Check,
  CircleHelp,
  Copy,
  Mail,
  MapPin,
  Pencil,
  Repeat,
  Trash2,
  Users,
  Video,
  X,
} from "lucide-react";

import { SenderAvatar } from "@/components/mail/sender-avatar";
import { Button } from "@/components/ui/button";
import { Popover, PopoverAnchor, PopoverContent } from "@/components/ui/popover";
import { startCompose } from "@/features/compose/store";
import { useMail } from "@/features/mail/store";
import { personOf } from "@/features/mail/types";
import type { Answer, EventDetail_Serialize } from "@/lib/bindings";
import { openExternal } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import {
  plainNotes,
  useCalendarActions,
  useDefaultCalendar,
  useEventDetail,
  type Calendar,
  type Occurrence,
} from "./data";
import { copyOf } from "./fields";
import { ruleText } from "./rule";
import { useCalendar } from "./store";
import { reminderText, whenText, whenTextOn } from "./time";

/**
 * Wraps what shows an event; `id` tells apart the pieces of one that spans several days, and
 * `day` is the day of the piece, if it has one.
 */
export function EventPopover({
  event,
  day,
  calendar,
  id,
  side = "right",
  children,
}: {
  event: Occurrence;
  day?: Date;
  calendar: Calendar | undefined;
  id: string;
  side?: "right" | "bottom";
  children: React.ReactElement;
}) {
  const open = useCalendar((s) => s.open === id);
  const setOpen = useCalendar((s) => s.setOpen);
  return (
    <Popover open={open} onOpenChange={(o) => !o && setOpen(null)}>
      <PopoverAnchor asChild>{children}</PopoverAnchor>
      {open && (
        <PopoverContent
          side={side}
          align="start"
          sideOffset={8}
          collisionPadding={12}
          className="w-84 rounded-xl p-0 shadow-float"
          onOpenAutoFocus={(e) => e.preventDefault()}
        >
          <Details event={event} day={day} calendar={calendar} />
        </PopoverContent>
      )}
    </Popover>
  );
}

const ANSWERS: { id: Answer; label: string; icon: typeof Check; className: string }[] = [
  { id: "accepted", label: "Sì", icon: Check, className: "text-success" },
  { id: "tentative", label: "Forse", icon: CircleHelp, className: "text-warning" },
  { id: "declined", label: "No", icon: X, className: "text-destructive" },
];

export function AnswerButtons({
  value,
  onAnswer,
  disabled = false,
}: {
  value: Answer | null;
  onAnswer: (a: Answer) => void;
  disabled?: boolean;
}) {
  return (
    <div role="radiogroup" aria-label="Partecipi?" className="flex gap-1.5">
      {ANSWERS.map(({ id, label, icon: Icon, className }) => (
        <Button
          key={id}
          role="radio"
          aria-checked={value === id}
          variant="outline"
          size="sm"
          disabled={disabled}
          onClick={() => onAnswer(id)}
          className={cn("flex-1", value === id && "border-primary bg-selection")}
        >
          <Icon className={className} /> {label}
        </Button>
      ))}
    </div>
  );
}

const ANSWER_MARK: Record<Answer, { icon: typeof Check; className: string; label: string }> = {
  accepted: { icon: Check, className: "bg-success", label: "Partecipa" },
  tentative: { icon: CircleHelp, className: "bg-warning", label: "Forse" },
  declined: { icon: X, className: "bg-destructive", label: "Non partecipa" },
  needsAction: { icon: CircleHelp, className: "bg-muted-foreground", label: "Non ha risposto" },
};

export function Guests({
  detail,
}: {
  detail: Pick<EventDetail_Serialize, "fields" | "organizer">;
}) {
  const organizer = detail.organizer?.email.toLowerCase();
  return (
    <ul className="flex max-h-40 flex-col gap-1.5 overflow-y-auto">
      {detail.fields.attendees.map((a) => {
        const person = personOf(a);
        const { icon: Icon, className, label } = ANSWER_MARK[a.answer];
        return (
          <li key={a.email} title={a.email} className="flex items-center gap-2">
            <span className="relative">
              <SenderAvatar person={person} size={22} />
              {a.answer !== "needsAction" && (
                <span
                  role="img"
                  aria-label={label}
                  className={cn(
                    "absolute -right-1 -bottom-0.5 flex size-3 items-center justify-center rounded-full text-white ring-1 ring-popover",
                    className,
                  )}
                >
                  <Icon className="size-2" strokeWidth={4} />
                </span>
              )}
            </span>
            <span className="min-w-0 truncate">{person.name}</span>
            <span className="ml-auto shrink-0 text-xs text-muted-foreground">
              {a.email.toLowerCase() === organizer ? "Organizza" : a.optional ? "Facoltativo" : ""}
            </span>
          </li>
        );
      })}
    </ul>
  );
}

export function Line({ icon: Icon, children }: { icon: typeof Check; children: React.ReactNode }) {
  return (
    <div className="flex gap-2.5">
      <Icon className="mt-0.5 size-4 shrink-0 text-muted-foreground" strokeWidth={1.75} />
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}

function Details({
  event,
  day,
  calendar,
}: {
  event: Occurrence;
  day: Date | undefined;
  calendar: Calendar | undefined;
}) {
  const { data } = useEventDetail(event.id, event.at);
  const actions = useCalendarActions();
  const setOpen = useCalendar((s) => s.setOpen);
  const edit = useCalendar((s) => s.edit);
  const startNew = useCalendar((s) => s.startNew);
  const fallback = useDefaultCalendar();
  const target = calendar && !calendar.readOnly ? calendar : fallback;
  const fields = data?.fields;
  const rule = fields ? ruleText(fields.recurrence, fields.when.start, fields.when.allDay) : "";
  const notes = fields ? plainNotes(fields.description) : "";
  const others = (fields?.attendees ?? []).filter(
    (a) => a.email.toLowerCase() !== calendar?.account?.email.toLowerCase(),
  );
  const invited = event.myAnswer !== null && !event.editable;
  const [when, started] = day ? whenTextOn(event, day) : [whenText(event), ""];
  return (
    <div className="flex flex-col text-sm select-text">
      <header className="flex items-start gap-2.5 p-4 pb-3">
        <span
          aria-hidden
          className="mt-1.5 size-3 shrink-0 rounded-[4px]"
          style={{ background: calendar?.color }}
        />
        <div className="min-w-0 flex-1">
          <h3 className="font-display text-base leading-snug font-semibold break-words">
            {event.summary || "Senza titolo"}
          </h3>
          <p className="text-muted-foreground">{when}</p>
          {started && <p className="text-xs text-muted-foreground">{started}</p>}
        </div>
        <div className="-mt-1 -mr-1.5 flex">
          {others.length > 0 && (
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Scrivi agli invitati"
              title="Scrivi agli invitati"
              onClick={() => {
                setOpen(null);
                void startCompose({
                  accountId: calendar?.accountId ?? null,
                  to: others.map(({ name, email }) => ({ name, email })),
                  patch: { subject: event.summary },
                });
              }}
            >
              <Mail />
            </Button>
          )}
          {event.editable && (
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Modifica"
              title="Modifica"
              onClick={() => edit({ kind: "event", id: event.id, at: event.at })}
            >
              <Pencil />
            </Button>
          )}
          {fields && target && (
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Duplica"
              title="Duplica"
              onClick={() => {
                const { start, end, allDay } = fields.when;
                const copy = {
                  fields: copyOf(fields, event.editable, calendar?.account?.email),
                  calendar: target.id,
                };
                // From the Home too: the editor is in the calendar.
                useMail.getState().setSection("calendar");
                startNew({ start, end, allDay, copy });
              }}
            >
              <Copy />
            </Button>
          )}
          {!calendar?.readOnly && (
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Elimina"
              title="Elimina"
              className="hover:text-destructive"
              onClick={() => {
                setOpen(null);
                void actions.remove(event);
              }}
            >
              <Trash2 />
            </Button>
          )}
        </div>
      </header>
      <div className="flex max-h-[50vh] flex-col gap-2.5 overflow-y-auto px-4 pb-4">
        {event.conferenceUrl && (
          <Button
            size="sm"
            className="self-start"
            onClick={() => openExternal(event.conferenceUrl!)}
          >
            <Video /> Partecipa alla videochiamata
          </Button>
        )}
        {rule && <Line icon={Repeat}>{rule}</Line>}
        {event.location && (
          <Line icon={MapPin}>
            <span className="break-words">{event.location}</span>
          </Line>
        )}
        {data && data.fields.attendees.length > 0 && (
          <Line icon={Users}>
            <Guests detail={data} />
          </Line>
        )}
        {notes && (
          <Line icon={AlignLeft}>
            <p className="max-h-40 overflow-y-auto break-words whitespace-pre-wrap">{notes}</p>
          </Line>
        )}
        {fields && fields.reminders !== null && fields.reminders.length > 0 && (
          <Line icon={Bell}>{fields.reminders.map(reminderText).join(", ")}</Line>
        )}
        {calendar && (
          <Line icon={CalendarDays}>
            {calendar.name}
            {calendar.account && (
              <span className="text-muted-foreground"> · {calendar.account.label}</span>
            )}
          </Line>
        )}
      </div>
      {invited && (
        <footer className="flex flex-col gap-2 border-t p-3">
          <span className="px-1 text-xs text-muted-foreground">Partecipi?</span>
          <AnswerButtons value={event.myAnswer} onAnswer={(a) => void actions.respond(event, a)} />
        </footer>
      )}
    </div>
  );
}
