/** The hours on a phone: one or three wide days that follow the finger (docs/UI_SPEC.md §19). */
import { Plus } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { useSettings } from "@/lib/settings";
import { cn } from "@/lib/utils";

import type { Calendar, Occurrence } from "./data";
import { EventBlock, EventLine } from "./event-chip";
import { EventPopover } from "./event-popover";
import { shiftDay } from "./navigate";
import { WeekStrip } from "./phone-strip";
import { keyOfEvent, useCalendar } from "./store";
import {
  addDays,
  atMinutes,
  isLong,
  layoutBars,
  layoutDay,
  MINUTE,
  minutesOf,
  sameDay,
  timeText,
  touches,
} from "./time";

const HOUR_PX = 56;
const LINE = 21;
const HOURS = 46;
/** Rows of whole days before they scroll. */
const LANES = 3;
/** How long after the last movement the days have stopped, where nothing says it. */
const STILL = 140;
const WEEKDAY = new Intl.DateTimeFormat("it-IT", { weekday: "short", day: "numeric" });
const px = (minutes: number) => (minutes / 60) * HOUR_PX;

export function PhoneGrid({
  day,
  week,
  count,
  events,
  calendars,
  now,
}: {
  /** The first day on screen. */
  day: Date;
  /** The days of its week. */
  week: Date[];
  /** Days side by side. */
  count: 1 | 3;
  events: Occurrence[];
  calendars: Map<number, Calendar>;
  now: number;
}) {
  const { dayStart, dayEnd, duration, weekends } = useSettings().calendar;
  const setDay = useCalendar((s) => s.setDay);
  const [width, setWidth] = useState(0);
  const across = useRef<HTMLDivElement>(null);
  const down = useRef<HTMLDivElement>(null);
  const top = useRef<HTMLDivElement>(null);
  /** The half hour touched once: touching it again writes an event there. */
  const [spot, setSpot] = useState<number | null>(null);

  // As many days again on both sides, ready for the finger.
  const days = useMemo(
    () => Array.from({ length: count * 3 }, (_, i) => shiftDay(day, i - count, weekends)),
    [day, count, weekends],
  );
  const shown = days.slice(count, count * 2);

  useLayoutEffect(() => {
    const el = across.current;
    if (!el) return;
    const measure = () => setWidth(el.clientWidth / count);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [count]);

  /** The names of the days follow the hours. */
  const follow = useCallback(() => {
    if (top.current && across.current)
      top.current.style.transform = `translateX(${-across.current.scrollLeft}px)`;
  }, []);
  // The chosen day is back in its place before anything is painted.
  useLayoutEffect(() => {
    if (!across.current || width === 0) return;
    across.current.scrollLeft = count * width;
    follow();
  }, [day, width, count, follow]);

  // The days have stopped: the first one on screen is the chosen one.
  const still = useRef<ReturnType<typeof setTimeout>>(undefined);
  const touching = useRef(false);
  const settle = useCallback(() => {
    const el = across.current;
    if (!el || width === 0 || touching.current) return;
    const by = Math.round(el.scrollLeft / width) - count;
    const next = days[by + count];
    if (by !== 0 && next) setDay(next);
  }, [width, count, days, setDay]);
  const later = useCallback(() => {
    clearTimeout(still.current);
    still.current = setTimeout(settle, STILL);
  }, [settle]);
  useEffect(() => () => clearTimeout(still.current), []);

  // Opens on the working hours, or a little before now.
  useLayoutEffect(() => {
    const at = sameDay(day, Date.now()) ? minutesOf(Date.now()) - 90 : dayStart * 60 - 30;
    down.current?.scrollTo({ top: px(Math.max(0, at)) });
    // From one day to another the hours stay where they are.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [dayStart, count]);

  const timed = useMemo(() => events.filter((e) => !isLong(e)), [events]);
  const long = useMemo(() => events.filter(isLong), [events]);
  // Three groups, so that an event that began before says its name on screen too.
  const bars = useMemo(
    () =>
      [0, 1, 2].map((g) => {
        const group = days.slice(g * count, (g + 1) * count);
        return { group, bars: layoutBars(long, group) };
      }),
    [days, long, count],
  );
  const lanes = Math.max(0, ...bars.flatMap((g) => g.bars.map((b) => b.lane + 1)));

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <WeekStrip
        days={week}
        day={day}
        shown={shown}
        events={events}
        calendars={calendars}
        now={now}
        onDay={setDay}
        onWeek={(by) => setDay(addDays(day, 7 * by))}
      />
      {(count > 1 || lanes > 0) && (
        <div
          className="shrink-0 overflow-x-hidden overflow-y-auto border-b"
          style={{ paddingLeft: HOURS, maxHeight: `calc(${LANES * LINE}px + 2.5rem)` }}
        >
          <div className="overflow-x-clip">
            <div ref={top} className="will-change-transform" style={{ width: width * days.length }}>
              {count > 1 && (
                <div className="flex">
                  {days.map((d) => (
                    <button
                      key={d.getTime()}
                      type="button"
                      onClick={() => setDay(d)}
                      style={{ width }}
                      className={cn(
                        "truncate py-1.5 text-center text-xs font-medium capitalize",
                        sameDay(d, now) && "text-primary",
                      )}
                    >
                      {WEEKDAY.format(d)}
                    </button>
                  ))}
                </div>
              )}
              {lanes > 0 && (
                <div className="relative my-1" style={{ height: lanes * LINE }}>
                  {bars.flatMap(({ group, bars }, g) =>
                    bars.map((b) => {
                      const id = `${keyOfEvent(b.event)}@strip${group[0]!.getTime()}`;
                      const calendar = calendars.get(b.event.calendarId);
                      return (
                        <EventPopover
                          key={id}
                          id={id}
                          event={b.event}
                          calendar={calendar}
                          side="bottom"
                        >
                          <EventLine
                            event={b.event}
                            calendar={calendar}
                            past={b.event.end < now}
                            className="absolute !text-xs"
                            style={{
                              top: b.lane * LINE,
                              left: (g * count + b.from) * width + 2,
                              width: (b.to - b.from + 1) * width - 4,
                            }}
                            onClick={() => useCalendar.getState().setOpen(id)}
                          />
                        </EventPopover>
                      );
                    }),
                  )}
                </div>
              )}
            </div>
          </div>
        </div>
      )}
      <div
        ref={down}
        className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto overscroll-contain"
      >
        <div className="flex pb-20" style={{ height: 24 * HOUR_PX + 80 }}>
          <div className="relative shrink-0" style={{ width: HOURS }}>
            {Array.from({ length: 23 }, (_, i) => (
              <span
                key={i}
                className="absolute right-1.5 -translate-y-1/2 text-2xs text-muted-foreground tabular"
                style={{ top: (i + 1) * HOUR_PX }}
              >
                {String(i + 1).padStart(2, "0")}:00
              </span>
            ))}
          </div>
          <div
            ref={across}
            data-time-grid
            className="flex min-w-0 flex-1 snap-x snap-mandatory overflow-x-auto overflow-y-hidden overscroll-x-contain [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
            onScroll={() => {
              follow();
              later();
            }}
            onTouchStart={() => (touching.current = true)}
            onTouchEnd={() => {
              touching.current = false;
              later();
            }}
            onTouchCancel={() => {
              touching.current = false;
              later();
            }}
          >
            {days.map((d) => (
              <DayColumn
                key={d.getTime()}
                day={d}
                width={width}
                events={timed}
                calendars={calendars}
                now={now}
                hours={[dayStart, dayEnd]}
                spot={spot !== null && sameDay(spot, d) ? spot : null}
                onSpot={(at) => {
                  if (at !== spot) return setSpot(at);
                  setSpot(null);
                  useCalendar
                    .getState()
                    .startNew({ start: at, end: at + duration * MINUTE, allDay: false });
                }}
              />
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}

function DayColumn({
  day,
  width,
  events,
  calendars,
  now,
  hours: [from, to],
  spot,
  onSpot,
}: {
  day: Date;
  width: number;
  events: Occurrence[];
  calendars: Map<number, Calendar>;
  now: number;
  /** Working hours, lighter than the rest. */
  hours: [number, number];
  spot: number | null;
  onSpot: (at: number) => void;
}) {
  const placed = useMemo(
    () =>
      layoutDay(
        events.filter((e) => touches(e, day)),
        day,
      ),
    [events, day],
  );
  return (
    <div
      className="relative shrink-0 snap-start border-l"
      style={{
        width,
        height: 24 * HOUR_PX,
        backgroundImage: "linear-gradient(to bottom, var(--border) 1px, transparent 1px)",
        backgroundSize: `100% ${HOUR_PX}px`,
      }}
      onClick={(e) => {
        const target = e.target as Element;
        // What opens over the grid reaches it through React.
        if (target.closest("[data-event]") || !e.currentTarget.contains(target)) return;
        const minutes = ((e.clientY - e.currentTarget.getBoundingClientRect().top) / HOUR_PX) * 60;
        onSpot(atMinutes(day, Math.max(0, Math.min(1410, Math.floor(minutes / 30) * 30))));
      }}
    >
      {[
        [0, from],
        [to, 24],
      ].map(([a, b]) => (
        <div
          key={a}
          className="pointer-events-none absolute inset-x-0 bg-canvas/45"
          style={{ top: a! * HOUR_PX, height: (b! - a!) * HOUR_PX }}
        />
      ))}
      {placed.map((p) => {
        const id = `${keyOfEvent(p.event)}@${day.getTime()}`;
        const share = 100 / p.columns;
        const calendar = calendars.get(p.event.calendarId);
        return (
          <EventPopover
            key={id}
            id={id}
            event={p.event}
            day={day}
            calendar={calendar}
            side="bottom"
          >
            <EventBlock
              event={p.event}
              calendar={calendar}
              day={day}
              past={p.event.end < now}
              height={px(p.height) - 2}
              style={{
                top: px(p.top) + 1,
                left: `calc(${p.column * share}% + 1px)`,
                width: `calc(${share}% - 3px)`,
              }}
              onClick={() => useCalendar.getState().setOpen(id)}
            />
          </EventPopover>
        );
      })}
      {spot !== null && (
        <div
          className="pointer-events-none absolute inset-x-0.5 z-20 flex items-center gap-1 overflow-hidden rounded-md border-2 border-dashed border-primary bg-selection px-1.5 text-xs font-medium text-primary"
          style={{ top: px(minutesOf(spot)), height: HOUR_PX }}
        >
          <Plus className="size-4 shrink-0" /> {timeText(spot)}
        </div>
      )}
      {sameDay(day, now) && (
        <div
          aria-hidden
          className="pointer-events-none absolute inset-x-0 z-10 h-0.5 bg-destructive before:absolute before:-top-[3px] before:left-0 before:size-2 before:rounded-full before:bg-destructive"
          style={{ top: px(minutesOf(now)) - 1 }}
        />
      )}
    </div>
  );
}
