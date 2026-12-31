/** Days to touch, with a dot for each calendar that has something (docs/UI_SPEC.md §19). */
import { cn } from "@/lib/utils";

import type { Calendar, Occurrence } from "./data";
import { useSideways } from "./sideways";
import { dayText, sameDay, touches } from "./time";

const LETTER = new Intl.DateTimeFormat("it-IT", { weekday: "short" });

export function DayDots({
  day,
  events,
  calendars,
}: {
  day: Date;
  events: Occurrence[];
  calendars: Map<number, Calendar>;
}) {
  const colors = [
    ...new Set(
      events.filter((e) => touches(e, day)).map((e) => calendars.get(e.calendarId)?.color ?? ""),
    ),
  ].slice(0, 4);
  return (
    <span aria-hidden className="flex h-1.5 items-center justify-center gap-0.5">
      {colors.map((c) => (
        <span
          key={c}
          className="size-1.5 rounded-full"
          style={{ background: c || "var(--muted-foreground)" }}
        />
      ))}
    </span>
  );
}

/** The number of a day: full for the chosen one, in color for today. */
export function DayNumber({
  day,
  chosen,
  now,
  faint = false,
}: {
  day: Date;
  chosen: boolean;
  now: number;
  faint?: boolean;
}) {
  const today = sameDay(day, now);
  return (
    <span
      className={cn(
        "flex size-8 items-center justify-center rounded-full font-display text-[15px] font-medium tabular",
        faint && "text-muted-foreground/70",
        today && "font-bold text-primary",
        chosen && (today ? "bg-primary text-primary-foreground" : "bg-foreground text-background"),
      )}
    >
      {day.getDate()}
    </span>
  );
}

/** The week of the chosen day; a finger moved sideways goes to another one. */
export function WeekStrip({
  days,
  day,
  shown,
  events,
  calendars,
  now,
  onDay,
  onWeek,
}: {
  days: Date[];
  day: Date;
  /** Days in the grid below. */
  shown: Date[];
  events: Occurrence[];
  calendars: Map<number, Calendar>;
  now: number;
  onDay: (d: Date) => void;
  onWeek: (by: 1 | -1) => void;
}) {
  const sideways = useSideways(onWeek);
  return (
    <div className="flex shrink-0 border-b px-1 pb-1.5" {...sideways}>
      {days.map((d) => {
        const chosen = sameDay(d, day);
        return (
          <button
            key={d.getTime()}
            type="button"
            aria-label={dayText(d)}
            aria-current={chosen ? "date" : undefined}
            onClick={() => onDay(d)}
            className={cn(
              "flex min-w-0 flex-1 flex-col items-center gap-0.5 py-1",
              shown.length > 1 && shown.some((s) => sameDay(s, d)) && "bg-selection",
              shown.length > 1 && sameDay(shown[0]!, d) && "rounded-l-xl",
              shown.length > 1 && sameDay(shown.at(-1)!, d) && "rounded-r-xl",
            )}
          >
            <span className="text-2xs text-muted-foreground capitalize">{LETTER.format(d)}</span>
            <DayNumber day={d} chosen={chosen} now={now} />
            <DayDots day={d} events={events} calendars={calendars} />
          </button>
        );
      })}
    </div>
  );
}
