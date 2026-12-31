/** The calendar section: header, the chosen view and the editor (docs/UI_SPEC.md §10). */
import { ChevronLeft, ChevronRight, Plus } from "lucide-react";
import { useMemo } from "react";

import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { CalendarView as View } from "@/lib/bindings";
import { MenuButton } from "@/features/phone/menu-button";
import { PhonePage } from "@/features/phone/page";
import { isPhone } from "@/lib/platform";
import { useSettings } from "@/lib/settings";
import { displayKeys, keysFor } from "@/lib/shortcuts";

import { AgendaView } from "./agenda-view";
import { useCalendars, useEvents } from "./data";
import { EventEditor } from "./event-editor";
import { MonthView } from "./month-view";
import { newEventAt, periodOf } from "./navigate";
import { useNow } from "./now";
import { PhoneGrid } from "./phone-grid";
import { PhoneMonth } from "./phone-month";
import { Problems } from "./problems";
import { useCalendar } from "./store";
import { TimeGrid } from "./time-grid";
import { addDays, capital, monthName, monthOnly, rangeText } from "./time";
import { useCalendarView } from "./view";

const VIEWS: { id: View; label: string }[] = [
  { id: "day", label: "Giorno" },
  { id: "week", label: "Settimana" },
  { id: "month", label: "Mese" },
  { id: "agenda", label: "Agenda" },
];
const FULL_DAY = new Intl.DateTimeFormat("it-IT", {
  weekday: "long",
  day: "numeric",
  month: "long",
  year: "numeric",
});

export function CalendarSection() {
  const prefs = useSettings().calendar;
  const { custom } = useSettings().shortcuts;
  const day = useCalendar((s) => s.day);
  const setDay = useCalendar((s) => s.setDay);
  const step = useCalendar((s) => s.step);
  const jumps = useCalendar((s) => s.jumps);
  const agendaDay = useCalendar((s) => s.agendaDay);
  const editor = useCalendar((s) => s.editor);
  const startNew = useCalendar((s) => s.startNew);
  const now = useNow();
  const [view, setView] = useCalendarView();
  const days = useMemo(() => periodOf(view, day, prefs), [view, day, prefs]);
  const first = days[0]!;
  const last = days.at(-1)!;
  // On a phone the days around are ready for the finger.
  const hours = isPhone && (view === "day" || view === "week");
  const week = useMemo(() => periodOf("week", day, prefs), [day, prefs]);
  const { events } = useEvents(
    hours ? addDays(week[0]!, -7) : first,
    hours ? addDays(week.at(-1)!, 9) : last,
  );
  const { calendars } = useCalendars();
  const byId = useMemo(() => new Map(calendars.map((c) => [c.id, c])), [calendars]);
  const openDay = (d: Date) => {
    setDay(d);
    setView("day");
  };
  const title =
    view === "day"
      ? capital(FULL_DAY.format(day))
      : view === "week"
        ? rangeText(first, last)
        : monthName(view === "agenda" ? (agendaDay ?? day) : day);
  const key = (id: "calToday" | "calPrevious" | "calNext" | "calNew") => {
    const k = keysFor(id, custom)[0];
    return k ? <Kbd>{displayKeys(k)}</Kbd> : null;
  };

  const form = editor && (
    <EventEditor
      key={editor.kind === "new" ? `new${editor.key}` : `${editor.id}:${editor.at}`}
      target={editor}
    />
  );
  const body =
    view === "month" ? (
      <MonthView day={day} events={events} calendars={byId} now={now} onDay={openDay} />
    ) : view === "agenda" ? (
      <AgendaView key={jumps} day={day} calendars={byId} now={now} />
    ) : (
      <TimeGrid days={days} events={events} calendars={byId} now={now} onDay={openDay} />
    );

  if (isPhone) {
    const month = view === "agenda" ? (agendaDay ?? day) : day;
    const year = month.getFullYear();
    return (
      <>
        <section
          aria-label="Calendario"
          className="surface flex h-full flex-col overflow-hidden rounded-island"
        >
          <header className="flex shrink-0 items-center gap-1 px-4 pt-2 pb-2">
            <MenuButton />
            <h1 className="mr-auto min-w-0 font-display text-lg leading-6 font-semibold tracking-tight">
              <span className="block truncate">{monthOnly(month)}</span>
              {/* The year only when it is not this one. */}
              {year !== new Date(now).getFullYear() && (
                <span className="block text-xs leading-4 font-normal text-muted-foreground tabular">
                  {year}
                </span>
              )}
            </h1>
            <Button variant="ghost" size="sm" className="px-2" onClick={() => setDay(new Date())}>
              Oggi
            </Button>
            <Select value={view} onValueChange={(v) => setView(v as View)}>
              <SelectTrigger size="sm" className="gap-1 px-2.5" aria-label="Vista">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {VIEWS.map((v) => (
                  <SelectItem key={v.id} value={v.id}>
                    {v.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </header>
          <Problems what="calendars" />
          {view === "month" ? (
            <PhoneMonth day={day} events={events} calendars={byId} now={now} />
          ) : view === "agenda" ? (
            body
          ) : (
            <PhoneGrid
              key={view}
              day={day}
              week={week}
              count={view === "day" ? 1 : 3}
              events={events}
              calendars={byId}
              now={now}
            />
          )}
        </section>
        <PhonePage open={editor !== null} onBack={() => useCalendar.getState().edit(null)}>
          {form}
        </PhonePage>
      </>
    );
  }

  return (
    <div className="flex h-full gap-2">
      <section
        aria-label="Calendario"
        className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-island border surface shadow-island"
      >
        <header
          data-tauri-drag-region
          className="flex shrink-0 flex-wrap items-center gap-x-2 gap-y-1.5 px-4 pt-3 pb-3"
        >
          <h1
            data-tauri-drag-region
            className="mr-auto min-w-0 truncate font-display text-xl font-semibold tracking-tight"
          >
            {title}
          </h1>
          <div className="flex items-center">
            <Step label="Precedente" hint={key("calPrevious")} onClick={() => step(view, -1)}>
              <ChevronLeft />
            </Step>
            <Tooltip>
              <TooltipTrigger asChild>
                <Button variant="ghost" size="sm" onClick={() => setDay(new Date())}>
                  Oggi
                </Button>
              </TooltipTrigger>
              <TooltipContent>Torna a oggi {key("calToday")}</TooltipContent>
            </Tooltip>
            <Step label="Successivo" hint={key("calNext")} onClick={() => step(view, 1)}>
              <ChevronRight />
            </Step>
          </div>
          <ToggleGroup
            type="single"
            variant="outline"
            size="sm"
            aria-label="Vista"
            // The arrows go from one period to another, also right after choosing the view.
            rovingFocus={false}
            value={view}
            onValueChange={(v) => v && setView(v as View)}
          >
            {VIEWS.map((v) => (
              <ToggleGroupItem key={v.id} value={v.id} className="px-3">
                {v.label}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                size="sm"
                disabled={!calendars.some((c) => !c.readOnly)}
                onClick={() => startNew(newEventAt(day, prefs))}
              >
                <Plus /> Evento
              </Button>
            </TooltipTrigger>
            <TooltipContent>Nuovo evento {key("calNew")}</TooltipContent>
          </Tooltip>
        </header>
        <Problems what="calendars" />
        {body}
      </section>
      {form}
    </div>
  );
}

function Step({
  label,
  hint,
  onClick,
  children,
}: {
  label: string;
  hint: React.ReactNode;
  onClick: () => void;
  children: React.ReactNode;
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button variant="ghost" size="icon-sm" aria-label={label} onClick={onClick}>
          {children}
        </Button>
      </TooltipTrigger>
      <TooltipContent>
        {label} {hint}
      </TooltipContent>
    </Tooltip>
  );
}
