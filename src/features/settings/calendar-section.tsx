import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { useCalendars } from "@/features/calendar/data";
import { reminderText } from "@/features/calendar/time";
import { useMail } from "@/features/mail/store";
import { useSettings, useUpdateSettings } from "@/lib/settings";

import { Row } from "./row";

const AUTO = "auto";
const hours = (from: number, to: number) =>
  Array.from({ length: to - from + 1 }, (_, i) => from + i).map(
    (h) => [String(h), `${String(h).padStart(2, "0")}:00`] as const,
  );

function Choice({
  label,
  hint,
  value,
  options,
  onChange,
}: {
  label: string;
  hint?: string;
  value: string;
  options: readonly (readonly [string, string])[];
  onChange: (v: string) => void;
}) {
  return (
    <Row label={label} hint={hint}>
      <Select value={value} onValueChange={onChange}>
        <SelectTrigger className="w-52" aria-label={label}>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {options.map(([id, text]) => (
            <SelectItem key={id} value={id}>
              {text}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </Row>
  );
}

/** Settings → Calendario e contatti (docs/UI_SPEC.md §12). */
export function CalendarSection() {
  const { calendar: c, contacts, ai } = useSettings();
  const { setCalendar, setContacts } = useUpdateSettings();
  const { calendars } = useCalendars();
  const toggle = (key: "weekends" | "weekNumbers" | "declined", label: string, hint?: string) => (
    <Row label={label} hint={hint} htmlFor={`calendar-${key}`}>
      <Switch
        id={`calendar-${key}`}
        checked={c[key]}
        onCheckedChange={(v) => setCalendar({ [key]: v })}
      />
    </Row>
  );
  return (
    <div>
      <Choice
        label="La settimana comincia di"
        value={String(c.weekStart)}
        options={[
          ["1", "Lunedì"],
          ["0", "Domenica"],
          ["6", "Sabato"],
        ]}
        onChange={(v) => setCalendar({ weekStart: Number(v) })}
      />
      <Choice
        label="La giornata comincia alle"
        hint="Le ore di lavoro sono più chiare delle altre, e il calendario si apre lì."
        value={String(c.dayStart)}
        options={hours(0, c.dayEnd - 1)}
        onChange={(v) => setCalendar({ dayStart: Number(v) })}
      />
      <Choice
        label="La giornata finisce alle"
        value={String(c.dayEnd)}
        options={hours(c.dayStart + 1, 24)}
        onChange={(v) => setCalendar({ dayEnd: Number(v) })}
      />
      {toggle("weekends", "Mostra sabato e domenica")}
      {toggle("weekNumbers", "Mostra i numeri delle settimane")}
      {toggle("declined", "Mostra gli inviti rifiutati")}
      <Choice
        label="Durata dei nuovi eventi"
        value={String(c.duration)}
        options={[
          ["15", "15 minuti"],
          ["30", "30 minuti"],
          ["45", "45 minuti"],
          ["60", "1 ora"],
          ["90", "1 ora e mezza"],
          ["120", "2 ore"],
        ]}
        onChange={(v) => setCalendar({ duration: Number(v) })}
      />
      <Choice
        label="Promemoria dei nuovi eventi"
        value={c.reminder === null ? AUTO : String(c.reminder)}
        options={[
          [AUTO, "Quello del calendario"],
          ...[0, 5, 10, 15, 30, 60, 1440].map((m) => [String(m), reminderText(m)] as const),
        ]}
        onChange={(v) => setCalendar({ reminder: v === AUTO ? null : Number(v) })}
      />
      <Choice
        label="Calendario dei nuovi eventi"
        value={calendars.some((x) => x.id === c.defaultCalendar) ? String(c.defaultCalendar) : AUTO}
        options={[
          [AUTO, "Il principale"],
          ...calendars
            .filter((x) => !x.readOnly)
            .map((x) => [String(x.id), `${x.name} · ${x.account?.label ?? ""}`] as const),
        ]}
        onChange={(v) => setCalendar({ defaultCalendar: v === AUTO ? null : Number(v) })}
      />
      <Row
        label="Eventi dalle mail"
        hint="L'AI trova biglietti, pacchi e prenotazioni quando arrivano, e può metterli qui da sola."
      >
        <span className="mr-3 text-sm text-muted-foreground">
          {{ ask: "Spento", suggest: "Li propone", add: "Li aggiunge" }[ai.events]}
        </span>
        <Button
          size="sm"
          variant="outline"
          onClick={() =>
            useMail.getState().setSettingsOpen(true, "ai", "Leggi le mail e trova gli eventi")
          }
        >
          Cambia
        </Button>
      </Row>
      <Choice
        label="Ordina i contatti per"
        value={contacts.sort}
        options={[
          ["given", "Nome"],
          ["family", "Cognome"],
        ]}
        onChange={(v) => setContacts({ sort: v as typeof contacts.sort })}
      />
    </div>
  );
}
