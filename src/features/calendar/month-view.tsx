/** A month, week by week (docs/UI_SPEC.md §10). */
import { useLayoutEffect, useMemo, useRef, useState } from "react";

import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { isPhone } from "@/lib/platform";
import { useSettings } from "@/lib/settings";
import { cn } from "@/lib/utils";

import type { Calendar, Occurrence } from "./data";
import { useDayDrag } from "./day-drag";
import { EventLine } from "./event-chip";
import { EventPopover } from "./event-popover";
import { keyOfEvent, useCalendar } from "./store";
import {
  atMinutes,
  dateField,
  dayText,
  layoutBars,
  MINUTE,
  monthWeeks,
  sameDay,
  touches,
  weekNumber,
  type Bar,
} from "./time";
import { wheelSteps } from "./wheel";

const LINE = 24;
const WEEKDAY = new Intl.DateTimeFormat("it-IT", { weekday: "short" });
const DAY_MONTH = new Intl.DateTimeFormat("it-IT", { day: "numeric", month: "short" });

export function MonthView({
  day,
  events,
  calendars,
  now,
  onDay,
}: {
  day: Date;
  events: Occurrence[];
  calendars: Map<number, Calendar>;
  now: number;
  onDay: (d: Date) => void;
}) {
  const { weekStart, weekends, weekNumbers, duration, dayStart } = useSettings().calendar;
  const weeks = useMemo(
    () =>
      monthWeeks(day, weekStart).map((w) =>
        weekends ? w : w.filter((d) => d.getDay() !== 0 && d.getDay() !== 6),
      ),
    [day, weekStart, weekends],
  );
  const body = useRef<HTMLDivElement>(null);
  const [lines, setLines] = useState(3);
  // As many events as the cells have room for.
  useLayoutEffect(() => {
    const el = body.current;
    if (!el) return;
    const measure = () =>
      setLines(Math.max(1, Math.floor((el.clientHeight / weeks.length - 34) / LINE)));
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [weeks.length]);
  const drag = useDayDrag();
  const startNew = useCalendar((s) => s.startNew);
  const steps = useRef<ReturnType<typeof wheelSteps>>(null);
  // From one month to another. Lists that open over the calendar scroll by themselves.
  const onWheel = (e: React.WheelEvent) => {
    if (e.ctrlKey || !(e.target instanceof Node) || !e.currentTarget.contains(e.target)) return;
    steps.current ??= wheelSteps();
    const by = steps.current(
      Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY,
      e.timeStamp,
    );
    if (by !== 0) useCalendar.getState().step("month", by);
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col overscroll-contain" onWheel={onWheel}>
      <div className={cn("flex border-b", weekNumbers && "pl-8")}>
        {weeks[0]!.map((d) => (
          <div
            key={d.getDay()}
            className="flex-1 px-2 pb-1.5 text-right phone:px-0 phone:text-center text-2xs font-medium text-muted-foreground uppercase"
          >
            {WEEKDAY.format(d)}
          </div>
        ))}
      </div>
      <div ref={body} className="flex min-h-0 flex-1 flex-col">
        {weeks.map((days) => (
          <div key={days[0]!.getTime()} className="flex min-h-0 flex-1 border-b last:border-b-0">
            {weekNumbers && (
              <div className="w-8 shrink-0 pt-2 text-center text-2xs text-muted-foreground tabular">
                {weekNumber(days[0]!)}
              </div>
            )}
            <div className="relative flex min-w-0 flex-1">
              {days.map((d) => (
                <div
                  key={d.getTime()}
                  data-day={dateField(d)}
                  {...drag.handlers(null)}
                  onClick={isPhone ? () => onDay(d) : undefined}
                  onDoubleClick={() => {
                    const start = atMinutes(d, dayStart * 60 + 60);
                    startNew({ start, end: start + duration * MINUTE, allDay: false });
                  }}
                  className={cn(
                    "min-w-0 flex-1 touch-none border-r p-1.5 text-right last:border-r-0 phone:touch-pan-y phone:p-1 phone:text-center",
                    d.getMonth() !== day.getMonth() && "bg-canvas/40 text-muted-foreground",
                    drag.isTarget(d) && "bg-selection",
                  )}
                >
                  <button
                    type="button"
                    aria-label={`Apri ${dayText(d)}`}
                    onClick={() => onDay(d)}
                    onPointerDown={(e) => e.stopPropagation()}
                    className={cn(
                      "inline-flex h-6 min-w-6 items-center justify-center rounded-full px-1 text-xs tabular hover:bg-hover",
                      sameDay(d, now) &&
                        "bg-primary font-semibold text-primary-foreground hover:bg-primary",
                    )}
                  >
                    {d.getDate() === 1 ? DAY_MONTH.format(d) : d.getDate()}
                  </button>
                </div>
              ))}
              <WeekEvents
                days={days}
                events={events}
                calendars={calendars}
                lines={lines}
                now={now}
                drag={drag}
              />
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}

function WeekEvents({
  days,
  events,
  calendars,
  lines,
  now,
  drag,
}: {
  days: Date[];
  events: Occurrence[];
  calendars: Map<number, Calendar>;
  lines: number;
  now: number;
  drag: ReturnType<typeof useDayDrag>;
}) {
  const bars = useMemo(() => layoutBars(events, days), [events, days]);
  const width = 100 / days.length;
  const at = (
    b: Bar<Occurrence>,
    id: string,
    [from, to]: [Date, Date] | [],
    style?: React.CSSProperties,
  ) => (
    <EventPopover key={id} event={b.event} calendar={calendars.get(b.event.calendarId)} id={id}>
      <EventLine
        event={b.event}
        calendar={calendars.get(b.event.calendarId)}
        past={b.event.end < now}
        from={from}
        to={to}
        className={cn(style && "absolute", drag.dragging === keyOfEvent(b.event) && "opacity-50")}
        style={style}
        {...drag.handlers(b.event)}
        onClick={() => useCalendar.getState().setOpen(id)}
        onDoubleClick={(e) => {
          e.stopPropagation();
          if (b.event.editable)
            useCalendar.getState().edit({ kind: "event", id: b.event.id, at: b.event.at });
        }}
      />
    </EventPopover>
  );
  return (
    // Over the cells, which stay reachable between one event and another.
    <div className="pointer-events-none absolute inset-x-0 top-8 bottom-0 [&>*]:pointer-events-auto">
      {bars
        .filter((b) => {
          // The last line is for "altri", in the days that need it.
          const crowded = days
            .slice(b.from, b.to + 1)
            .some((_, i) => count(bars, b.from + i) > lines);
          return b.lane < (crowded ? lines - 1 : lines);
        })
        .map((b) =>
          at(
            b,
            `${keyOfEvent(b.event)}@${days[0]!.getTime()}`,
            // On a phone there is room for the name only.
            isPhone ? [] : [days[b.from]!, days[b.to]!],
            {
              top: b.lane * LINE,
              left: `calc(${b.from * width}% + 3px)`,
              width: `calc(${(b.to - b.from + 1) * width}% - 7px)`,
            },
          ),
        )}
      {days.map((d, i) => {
        const here = bars.filter((b) => b.from <= i && i <= b.to);
        if (count(bars, i) <= lines) return null;
        const hidden = here.filter((b) => {
          const crowded = days
            .slice(b.from, b.to + 1)
            .some((_, k) => count(bars, b.from + k) > lines);
          return b.lane >= (crowded ? lines - 1 : lines);
        }).length;
        if (hidden === 0) return null;
        return (
          <Popover key={d.getTime()}>
            <PopoverTrigger asChild>
              <button
                type="button"
                className="absolute h-5.5 truncate rounded-md px-1.5 text-left text-2xs font-medium text-muted-foreground hover:bg-hover"
                style={{
                  top: (lines - 1) * LINE,
                  left: `calc(${i * width}% + 3px)`,
                  width: `calc(${width}% - 7px)`,
                }}
              >
                {hidden === 1 ? "Un altro" : `Altri ${hidden}`}
              </button>
            </PopoverTrigger>
            <PopoverContent className="w-64 rounded-xl p-2 shadow-float" align="center">
              <div className="px-1.5 pt-1 pb-2 text-sm font-medium">{dayText(d)}</div>
              <div className="flex max-h-80 flex-col gap-0.5 overflow-y-auto">
                {here
                  .filter((b) => touches(b.event, d))
                  .sort((a, b) => a.lane - b.lane)
                  .map((b) => at(b, `${keyOfEvent(b.event)}@all`, [d, d]))}
              </div>
            </PopoverContent>
          </Popover>
        );
      })}
    </div>
  );
}

/** Lines the events of a day take. */
function count(bars: Bar<Occurrence>[], column: number): number {
  return Math.max(
    0,
    ...bars.filter((b) => b.from <= column && column <= b.to).map((b) => b.lane + 1),
  );
}
