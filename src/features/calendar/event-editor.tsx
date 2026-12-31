/** Everything about an event, in a panel beside the calendar (docs/UI_SPEC.md §10). */
import {
  AlignLeft,
  Bell,
  CalendarDays,
  Clock,
  Globe,
  Loader2,
  MapPin,
  Plus,
  Repeat,
  Trash2,
  Video,
  X,
} from "lucide-react";
import { useMemo, useState } from "react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import type { Address } from "@/features/compose/addresses";
import { RecipientsField } from "@/features/compose/recipients";
import type { Call, EventFields_Serialize } from "@/lib/bindings";
import { useSettings } from "@/lib/settings";
import { cn } from "@/lib/utils";

import { CallField } from "./call-field";
import {
  plainNotes,
  useCalendarActions,
  useCalendars,
  useDefaultCalendar,
  useEventDetail,
} from "./data";
import { emptyFields, validCall, withoutCall } from "./fields";
import {
  parseRule,
  ruleText,
  WEEKDAY_NAMES,
  WEEKDAYS,
  writeRule,
  type Freq,
  type Rule,
} from "./rule";
import { useCalendar, type EditorTarget } from "./store";
import {
  addDays,
  atMinutes,
  dateField,
  DAY,
  fromFields,
  fromUtcDay,
  HOUR,
  knownZone,
  LOCAL_ZONE,
  parseDateField,
  reminderText,
  startOfDay,
  toFields,
  utcDay,
} from "./time";

export function EventEditor({ target }: { target: EditorTarget }) {
  const edit = useCalendar((s) => s.edit);
  const { reminder } = useSettings().calendar;
  const existing = target.kind === "event";
  const { data, isError } = useEventDetail(
    existing ? target.id : -1,
    existing ? target.at : null,
    existing,
  );
  const fallback = useDefaultCalendar();
  const initial = useMemo((): EventFields_Serialize | null => {
    if (target.kind === "event") return data ? data.fields : null;
    if (target.copy) return target.copy.fields;
    return {
      ...emptyFields(target.start, target.end, target.allDay),
      summary: target.summary ?? "",
      attendees: target.attendees ?? [],
      reminders: reminder === null ? null : [reminder],
    };
  }, [target, data, reminder]);

  return (
    <aside
      aria-label={existing ? "Modifica evento" : "Nuovo evento"}
      className="flex w-[360px] shrink-0 flex-col overflow-hidden rounded-island border surface shadow-island phone:h-full phone:w-full"
    >
      {initial && (existing ? data : fallback) ? (
        <Form
          // A saved event may come back from the server while it is open: the form keeps its own.
          initial={initial}
          target={target.kind === "event" ? target : null}
          calendar={
            data?.calendarId ??
            (target.kind === "new" ? target.copy?.calendar : undefined) ??
            fallback!.id
          }
        />
      ) : (
        <div className="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center text-sm text-muted-foreground">
          {isError || (!existing && !fallback) ? (
            <>
              {isError
                ? "Questo evento non c'è più."
                : "Nessun calendario in cui scrivere: collega un account Google o iCloud."}
              <Button variant="outline" size="sm" onClick={() => edit(null)}>
                Chiudi
              </Button>
            </>
          ) : (
            <Loader2 className="size-5 animate-spin" />
          )}
        </div>
      )}
    </aside>
  );
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

function Form({
  initial: first,
  target,
  calendar: firstCalendar,
}: {
  initial: EventFields_Serialize;
  target: { id: number; at: number | null } | null;
  calendar: number;
}) {
  // What it opened with, whatever arrives later.
  const [initial] = useState(first);
  const [fromCalendar] = useState(firstCalendar);
  const [fields, setFields] = useState(first);
  const [notes, setNotes] = useState(() => plainNotes(first.description));
  const [calendar, setCalendar] = useState(firstCalendar);
  const [zoneOpen, setZoneOpen] = useState(
    () => knownZone(first.when.timeZone) !== LOCAL_ZONE && !first.when.allDay,
  );
  const [saving, setSaving] = useState(false);
  const { calendars } = useCalendars();
  const actions = useCalendarActions();
  const edit = useCalendar((s) => s.edit);
  const ask = useCalendar((s) => s.ask);
  const { when } = fields;
  const set = (patch: Partial<EventFields_Serialize>) => setFields((f) => ({ ...f, ...patch }));
  const chosen = calendars.find((c) => c.id === calendar);
  const notesChanged = notes !== plainNotes(initial.description);
  const changed = notesChanged || calendar !== fromCalendar || !same(fields, initial);
  const valid =
    (when.end > when.start || (when.end === when.start && !when.allDay)) && validCall(fields.call);
  const setCall = (call: Call | null) => {
    const old = fields.call;
    // The link may be written in the place or in the notes: there too.
    if (old?.kind === "link" && old.url && call?.kind !== "link") {
      setNotes((n) => withoutCall(n, old.url));
      return set({ call, location: withoutCall(fields.location, old.url) });
    }
    set({ call });
  };
  /** Deleting the link from a text takes the call away. */
  const forgets = (before: string, e: { target: { value: string } }) =>
    fields.call?.kind === "link" &&
    fields.call.url !== "" &&
    before.includes(fields.call.url) &&
    !e.target.value.includes(fields.call.url)
      ? { call: null }
      : {};
  const chooseCalendar = (id: number) => {
    setCalendar(id);
    // Only Google makes them.
    const google = calendars.find((c) => c.id === id)?.account?.provider === "gmail";
    if (!google && fields.call?.kind === "meet") set({ call: null });
  };

  const close = async () => {
    if (changed) {
      const yes = await ask({
        title: "Scartare le modifiche?",
        text: "Quello che hai scritto andrà perso.",
        choices: ["one"],
        confirm: "Scarta",
        destructive: true,
      });
      if (yes === null) return;
    }
    edit(null);
  };
  const save = async () => {
    if (!valid || saving) return;
    setSaving(true);
    const done = await actions.save(
      target,
      { ...fields, description: notesChanged ? notes : initial.description },
      calendar,
      target && {
        calendar: fromCalendar,
        ruleChanged: !same(fields.recurrence, initial.recurrence),
      },
    );
    setSaving(false);
    if (done) edit(null);
  };

  return (
    <form
      className="flex min-h-0 flex-1 flex-col"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
          e.preventDefault();
          void save();
        } else if (e.key === "Escape" && !e.defaultPrevented) {
          e.preventDefault();
          void close();
        }
      }}
    >
      <header data-tauri-drag-region className="flex items-center gap-1 px-4 pt-3 pb-1">
        <h2 className="mr-auto text-sm font-medium text-muted-foreground">
          {target ? "Modifica evento" : "Nuovo evento"}
        </h2>
        {target && (
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label="Elimina evento"
            className="text-muted-foreground hover:text-destructive"
            onClick={async () => {
              const guests = initial.attendees.length;
              if (await actions.remove({ ...target, summary: initial.summary, guests })) edit(null);
            }}
          >
            <Trash2 />
          </Button>
        )}
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          aria-label="Chiudi"
          className="text-muted-foreground"
          onClick={() => void close()}
        >
          <X />
        </Button>
      </header>
      <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-4 pb-4">
        <input
          autoFocus
          aria-label="Titolo"
          placeholder="Titolo"
          value={fields.summary}
          onChange={(e) => set({ summary: e.target.value })}
          className="w-full bg-transparent py-1 font-display text-xl font-semibold tracking-tight outline-none placeholder:text-muted-foreground/60"
        />
        <WhenFields
          when={when}
          onChange={(w) => set({ when: w })}
          zoneOpen={zoneOpen}
          onZone={() => setZoneOpen(true)}
        />
        {when.end < when.start && (
          <p className="text-xs text-destructive">La fine è prima dell'inizio.</p>
        )}
        <Field icon={Repeat}>
          <RepeatFields fields={fields} onChange={(recurrence) => set({ recurrence })} />
        </Field>
        <div className="-mx-4 border-t">
          <RecipientsField
            label="Invitati"
            value={fields.attendees.map(({ name, email }) => ({ name, email }))}
            onChange={(list: Address[]) =>
              set({
                attendees: list.map(
                  (a) =>
                    fields.attendees.find(
                      (x) => x.email.toLowerCase() === a.email.toLowerCase(),
                    ) ?? { name: a.name, email: a.email, answer: "needsAction", optional: false },
                ),
              })
            }
          />
          {fields.attendees.length > 0 && chosen && (
            <p className="px-4 pt-1.5 text-2xs text-muted-foreground">
              {chosen.schedules
                ? "Gli invitati riceveranno un messaggio con l'invito e le modifiche."
                : "Questo calendario non spedisce gli inviti: avvisa tu gli invitati."}
            </p>
          )}
        </div>
        <Field icon={MapPin}>
          <Input
            aria-label="Luogo"
            placeholder="Luogo"
            value={fields.location}
            onChange={(e) => set({ location: e.target.value, ...forgets(fields.location, e) })}
          />
        </Field>
        <Field icon={Video}>
          <CallField
            value={fields.call}
            meet={chosen?.account?.provider === "gmail"}
            saved={initial.call?.kind === "link" ? initial.call.url : null}
            onChange={setCall}
          />
        </Field>
        <Field icon={AlignLeft}>
          <textarea
            aria-label="Note"
            placeholder="Note"
            rows={4}
            value={notes}
            onChange={(e) => {
              setNotes(e.target.value);
              set(forgets(notes, e));
            }}
            className="w-full resize-y rounded-md border border-input bg-transparent px-3 py-2 text-sm shadow-xs outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 dark:bg-input/30"
          />
        </Field>
        <Field icon={Bell}>
          <Reminders value={fields.reminders} onChange={(reminders) => set({ reminders })} />
        </Field>
        <Field icon={CalendarDays}>
          <Select value={String(calendar)} onValueChange={(v) => chooseCalendar(Number(v))}>
            <SelectTrigger className="w-full" aria-label="Calendario">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {calendars
                .filter((c) => !c.readOnly || c.id === fromCalendar)
                .map((c) => (
                  <SelectItem key={c.id} value={String(c.id)}>
                    <span
                      aria-hidden
                      className="size-2.5 rounded-[3px]"
                      style={{ background: c.color }}
                    />
                    {c.name}
                    <span className="text-muted-foreground">{c.account?.label}</span>
                  </SelectItem>
                ))}
            </SelectContent>
          </Select>
        </Field>
        <label className="flex items-center justify-between gap-3 pl-6.5 text-sm">
          Mostrami occupato
          <Switch checked={fields.busy} onCheckedChange={(busy) => set({ busy })} />
        </label>
      </div>
      <footer className="flex justify-end gap-2 border-t p-3">
        <Button type="button" variant="ghost" size="sm" onClick={() => void close()}>
          Annulla
        </Button>
        <Button
          type="submit"
          size="sm"
          disabled={!valid || saving || (target !== null && !changed)}
        >
          {saving && <Loader2 className="animate-spin" />}
          Salva
        </Button>
      </footer>
    </form>
  );
}

function Field({ icon: Icon, children }: { icon: typeof Bell; children: React.ReactNode }) {
  return (
    <div className="flex gap-2.5">
      <Icon className="mt-2.5 size-4 shrink-0 text-muted-foreground" strokeWidth={1.75} />
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}

type When = EventFields_Serialize["when"];

function WhenFields({
  when,
  onChange,
  zoneOpen,
  onZone,
}: {
  when: When;
  onChange: (w: When) => void;
  zoneOpen: boolean;
  onZone: () => void;
}) {
  const zone = knownZone(when.timeZone);
  const length = when.end - when.start;
  const a = when.allDay
    ? { date: dateField(fromUtcDay(when.start)), time: "" }
    : toFields(when.start, zone);
  const b = when.allDay
    ? { date: dateField(fromUtcDay(when.end - DAY)), time: "" }
    : toFields(when.end, zone);

  /** The end follows the start. */
  const setStart = (date: string, time: string) => {
    if (when.allDay) {
      const day = parseDateField(date);
      if (day) onChange({ ...when, start: utcDay(day), end: utcDay(day) + length });
      return;
    }
    const start = fromFields(date, time, zone);
    if (start !== null) onChange({ ...when, start, end: start + Math.max(0, length) });
  };
  const setEnd = (date: string, time: string) => {
    if (when.allDay) {
      const day = parseDateField(date);
      if (day) onChange({ ...when, end: utcDay(day) + DAY });
      return;
    }
    const end = fromFields(date, time, zone);
    if (end !== null) onChange({ ...when, end });
  };
  const setAllDay = (allDay: boolean) => {
    if (allDay) {
      const [first, last] = [startOfDay(when.start), startOfDay(when.end - 1)];
      onChange({
        start: utcDay(first),
        end: utcDay(last < first ? first : last) + DAY,
        allDay,
        timeZone: null,
      });
    } else {
      const start = atMinutes(fromUtcDay(when.start), 9 * 60);
      const last = addDays(fromUtcDay(when.end), -1);
      const end = Math.max(atMinutes(last, 10 * 60), start + HOUR);
      onChange({ start, end, allDay, timeZone: LOCAL_ZONE });
    }
  };

  return (
    <Field icon={Clock}>
      <div className="flex flex-col gap-2">
        <label className="flex h-9 items-center justify-between gap-3 text-sm">
          Tutto il giorno
          <Switch checked={when.allDay} onCheckedChange={setAllDay} />
        </label>
        {(
          [
            ["Inizio", a, setStart],
            ["Fine", b, setEnd],
          ] as const
        ).map(([label, value, change]) => (
          <div key={label} className="flex items-center gap-2">
            <span className="w-10 shrink-0 text-xs text-muted-foreground">{label}</span>
            <Draft
              type="date"
              aria-label={`${label}: giorno`}
              value={value.date}
              onValue={(v) => change(v, value.time)}
              className="min-w-0 flex-1 px-2 tabular"
            />
            {!when.allDay && (
              <Draft
                type="time"
                step={300}
                aria-label={`${label}: ora`}
                value={value.time}
                onValue={(v) => change(value.date, v)}
                className="w-24 shrink-0 px-2 tabular"
              />
            )}
          </div>
        ))}
        {!when.allDay &&
          (zoneOpen ? (
            <ZoneSelect value={zone} onChange={(z) => moveZone(when, zone, z, onChange)} />
          ) : (
            <button
              type="button"
              onClick={onZone}
              className="flex items-center gap-1.5 self-start text-xs text-muted-foreground hover:text-foreground"
            >
              <Globe className="size-3.5" /> Fuso orario
            </button>
          ))}
      </div>
    </Field>
  );
}

/** Another time zone keeps the time as written: 10:00 there instead of 10:00 here. */
function moveZone(when: When, from: string, to: string, onChange: (w: When) => void) {
  const a = toFields(when.start, from);
  const start = fromFields(a.date, a.time, to) ?? when.start;
  onChange({ ...when, start, end: start + when.end - when.start, timeZone: to });
}

/** A date or time field that keeps what is being typed until it means something. */
function Draft({
  value,
  onValue,
  ...props
}: Omit<React.ComponentProps<typeof Input>, "value"> & {
  value: string;
  onValue: (v: string) => void;
}) {
  const [typing, setTyping] = useState<string | null>(null);
  return (
    <Input
      {...props}
      required
      value={typing ?? value}
      onChange={(e) => {
        setTyping(e.target.value);
        if (e.target.value) onValue(e.target.value);
      }}
      onBlur={() => setTyping(null)}
    />
  );
}

function ZoneSelect({ value, onChange }: { value: string; onChange: (z: string) => void }) {
  const zones = useMemo(() => {
    const all = Intl.supportedValuesOf("timeZone");
    return all.includes(value) ? all : [value, ...all];
  }, [value]);
  return (
    <Select value={value} onValueChange={onChange}>
      <SelectTrigger size="sm" className="w-full" aria-label="Fuso orario">
        <SelectValue />
      </SelectTrigger>
      <SelectContent className="max-h-72">
        {zones.map((z) => (
          <SelectItem key={z} value={z}>
            {z.replaceAll("_", " ")}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

const UNITS: Record<Freq, string> = {
  DAILY: "giorni",
  WEEKLY: "settimane",
  MONTHLY: "mesi",
  YEARLY: "anni",
};
const FOREVER = { kind: "never" } as const;
const WORKDAYS = ["MO", "TU", "WE", "TH", "FR"];

function RepeatFields({
  fields,
  onChange,
}: {
  fields: EventFields_Serialize;
  onChange: (recurrence: string[]) => void;
}) {
  const { recurrence, when } = fields;
  const rule = parseRule(recurrence);
  const [custom, setCustom] = useState(false);
  const plain =
    rule !== null && rule !== "other" && rule.interval === 1 && rule.end.kind === "never";
  const preset =
    rule === null
      ? "none"
      : rule === "other"
        ? "other"
        : custom || !plain
          ? "custom"
          : rule.days.length === 0
            ? rule.freq
            : same(rule.days, WORKDAYS)
              ? "workdays"
              : "custom";
  const write = (r: Rule | null) => onChange(writeRule(r, when.allDay, recurrence));
  const today = WEEKDAYS[(when.allDay ? fromUtcDay(when.start) : new Date(when.start)).getDay()]!;
  const choose = (v: string) => {
    setCustom(v === "custom");
    if (v === "none") write(null);
    else if (v === "workdays") write({ freq: "WEEKLY", interval: 1, days: WORKDAYS, end: FOREVER });
    else if (v === "custom")
      write(
        rule && rule !== "other"
          ? rule
          : { freq: "WEEKLY", interval: 1, days: [today], end: FOREVER },
      );
    else write({ freq: v as Freq, interval: 1, days: [], end: FOREVER });
  };
  const r = rule !== null && rule !== "other" ? rule : null;

  return (
    <div className="flex flex-col gap-2">
      <Select value={preset} onValueChange={choose}>
        <SelectTrigger className="w-full" aria-label="Ripetizione">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="none">Non si ripete</SelectItem>
          <SelectItem value="DAILY">Ogni giorno</SelectItem>
          <SelectItem value="workdays">Ogni giorno feriale</SelectItem>
          <SelectItem value="WEEKLY">Ogni settimana</SelectItem>
          <SelectItem value="MONTHLY">Ogni mese</SelectItem>
          <SelectItem value="YEARLY">Ogni anno</SelectItem>
          <SelectItem value="custom">Personalizza…</SelectItem>
          {preset === "other" && (
            <SelectItem value="other">In giorni particolari (come ora)</SelectItem>
          )}
        </SelectContent>
      </Select>
      {preset === "custom" && r && (
        <div className="flex flex-col gap-2.5 rounded-lg border p-3">
          <div className="flex items-center gap-2 text-sm">
            Ogni
            <Input
              type="number"
              min={1}
              max={99}
              aria-label="Intervallo"
              value={r.interval}
              onChange={(e) =>
                write({ ...r, interval: Math.max(1, Math.min(99, Number(e.target.value) || 1)) })
              }
              className="h-8 w-16 tabular"
            />
            <Select
              value={r.freq}
              onValueChange={(v) =>
                write({ ...r, freq: v as Freq, days: v === "WEEKLY" ? [today] : [] })
              }
            >
              <SelectTrigger size="sm" className="flex-1" aria-label="Unità">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {(Object.keys(UNITS) as Freq[]).map((f) => (
                  <SelectItem key={f} value={f}>
                    {UNITS[f]}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
          {r.freq === "WEEKLY" && (
            <div className="flex justify-between" role="group" aria-label="Giorni">
              {[...WEEKDAYS.slice(1), "SU" as const].map((d) => {
                const days = r.days.length > 0 ? r.days : [today];
                const on = days.includes(d);
                return (
                  <button
                    key={d}
                    type="button"
                    aria-pressed={on}
                    aria-label={WEEKDAY_NAMES[d]}
                    onClick={() => {
                      const next = on ? days.filter((x) => x !== d) : [...days, d];
                      if (next.length > 0) write({ ...r, days: next });
                    }}
                    className={cn(
                      "size-8 rounded-full border text-xs font-medium uppercase",
                      on && "border-primary bg-primary text-primary-foreground",
                    )}
                  >
                    {WEEKDAY_NAMES[d]![0]}
                  </button>
                );
              })}
            </div>
          )}
          <RuleEnd rule={r} start={when.start} onChange={write} />
        </div>
      )}
      {preset === "custom" && r && (
        <p className="text-xs text-muted-foreground">
          {ruleText(recurrence, when.start, when.allDay)}
        </p>
      )}
    </div>
  );
}

function RuleEnd({
  rule,
  start,
  onChange,
}: {
  rule: Rule;
  start: number;
  onChange: (r: Rule) => void;
}) {
  const { end } = rule;
  return (
    <div className="flex items-center gap-2 text-sm">
      <Select
        value={end.kind}
        onValueChange={(v) =>
          onChange({
            ...rule,
            end:
              v === "count"
                ? { kind: "count", count: 10 }
                : v === "until"
                  ? { kind: "until", day: addDays(startOfDay(start), 90) }
                  : FOREVER,
          })
        }
      >
        <SelectTrigger size="sm" className="flex-1" aria-label="Fine della ripetizione">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="never">Senza fine</SelectItem>
          <SelectItem value="until">Fino al</SelectItem>
          <SelectItem value="count">Per un numero di volte</SelectItem>
        </SelectContent>
      </Select>
      {end.kind === "until" && (
        <Draft
          type="date"
          aria-label="Ultimo giorno"
          className="h-8 w-34 px-2 tabular"
          value={dateField(end.day)}
          onValue={(v) => {
            const day = parseDateField(v);
            if (day) onChange({ ...rule, end: { kind: "until", day } });
          }}
        />
      )}
      {end.kind === "count" && (
        <Input
          type="number"
          min={1}
          max={999}
          aria-label="Volte"
          className="h-8 w-20 tabular"
          value={end.count}
          onChange={(e) =>
            onChange({
              ...rule,
              end: {
                kind: "count",
                count: Math.max(1, Math.min(999, Number(e.target.value) || 1)),
              },
            })
          }
        />
      )}
    </div>
  );
}

const REMINDERS = [0, 5, 10, 15, 30, 60, 120, 1440, 2 * 1440, 7 * 1440];

function Reminders({
  value,
  onChange,
}: {
  value: number[] | null;
  onChange: (r: number[] | null) => void;
}) {
  if (value === null || value.length === 0)
    return (
      <div className="flex items-center gap-2">
        <Select
          value={value === null ? "default" : "none"}
          onValueChange={(v) => onChange(v === "default" ? null : v === "none" ? [] : [Number(v)])}
        >
          <SelectTrigger className="w-full" aria-label="Promemoria">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="default">Promemoria del calendario</SelectItem>
            <SelectItem value="none">Nessun promemoria</SelectItem>
            {REMINDERS.map((m) => (
              <SelectItem key={m} value={String(m)}>
                {reminderText(m)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>
    );
  return (
    <div className="flex flex-col gap-2">
      {value.map((m, i) => (
        <div key={i} className="flex items-center gap-1">
          <Select
            value={String(m)}
            onValueChange={(v) => onChange(value.map((x, j) => (j === i ? Number(v) : x)))}
          >
            <SelectTrigger className="w-full" aria-label={`Promemoria ${i + 1}`}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {(REMINDERS.includes(m) ? REMINDERS : [m, ...REMINDERS]).map((x) => (
                <SelectItem key={x} value={String(x)}>
                  {reminderText(x)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label="Togli il promemoria"
            className="text-muted-foreground"
            onClick={() => onChange(value.filter((_, j) => j !== i))}
          >
            <X />
          </Button>
        </div>
      ))}
      {value.length < 5 && (
        <button
          type="button"
          onClick={() => onChange([...value, REMINDERS.find((m) => !value.includes(m)) ?? 10])}
          className="flex items-center gap-1.5 self-start text-xs text-muted-foreground hover:text-foreground"
        >
          <Plus className="size-3.5" /> Aggiungi promemoria
        </button>
      )}
    </div>
  );
}
