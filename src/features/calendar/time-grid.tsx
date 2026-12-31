/** One or more days by the hour (docs/UI_SPEC.md §10). */
import { useLayoutEffect, useMemo, useRef, useState } from "react";

import { useSettings } from "@/lib/settings";
import { cn } from "@/lib/utils";

import { useClosingClick } from "./closing-click";
import { useCalendarActions, type Calendar, type Occurrence } from "./data";
import { useDayDrag } from "./day-drag";
import { EventBlock, EventLine } from "./event-chip";
import { EventPopover } from "./event-popover";
import { keyOfEvent, useCalendar } from "./store";
import {
  addDays,
  atMinutes,
  dateField,
  dayTimeText,
  daysBetween,
  isLong,
  layoutBars,
  layoutDay,
  MINUTE,
  minutesOf,
  sameDay,
  startOfDay,
  touches,
  weekNumber,
} from "./time";

const HOUR_PX = 52;
const SNAP = 15;
const LINE = 24;
const WEEKDAY = new Intl.DateTimeFormat("it-IT", { weekday: "short" });
const px = (minutes: number) => (minutes / 60) * HOUR_PX;

type Drag = {
  kind: "create" | "move" | "resize";
  event: Occurrence | null;
  /** Where the pointer went down, and where it is. */
  from: { column: number; minutes: number };
  to: { column: number; minutes: number };
};

/** The time a drag would give. */
function result(drag: Drag, days: Date[]): { start: number; end: number } {
  const { from, to, event } = drag;
  const snap = (m: number) => Math.round(m / SNAP) * SNAP;
  if (!event) {
    const a = Math.floor(from.minutes / SNAP) * SNAP;
    const b = snap(to.minutes);
    const day = days[from.column]!;
    return b > a
      ? { start: atMinutes(day, a), end: atMinutes(day, Math.max(b, a + SNAP)) }
      : { start: atMinutes(day, b), end: atMinutes(day, a + SNAP) };
  }
  const by = snap(to.minutes - from.minutes);
  if (drag.kind === "resize") {
    const first = startOfDay(event.start);
    const end = atMinutes(first, minutesOf(event.start) + (event.end - event.start) / MINUTE + by);
    return { start: event.start, end: Math.max(end, event.start + SNAP * MINUTE) };
  }
  const moved = daysBetween(days[from.column]!, days[to.column]!);
  const start = atMinutes(addDays(startOfDay(event.start), moved), minutesOf(event.start) + by);
  return { start, end: start + event.end - event.start };
}

export function TimeGrid({
  days,
  events,
  calendars,
  now,
  onDay,
}: {
  days: Date[];
  events: Occurrence[];
  calendars: Map<number, Calendar>;
  now: number;
  onDay: (d: Date) => void;
}) {
  const { dayStart, dayEnd, duration, weekNumbers } = useSettings().calendar;
  const actions = useCalendarActions();
  const scroll = useRef<HTMLDivElement>(null);
  const grid = useRef<HTMLDivElement>(null);
  const down = useRef<{ x: number; y: number; moved: boolean } | null>(null);
  const taken = useRef<Event | null>(null);
  const [drag, setDrag] = useState<Drag | null>(null);
  const closing = useClosingClick();
  const editor = useCalendar((s) => s.editor);

  // Opens on the working hours.
  useLayoutEffect(() => {
    scroll.current?.scrollTo({ top: px(dayStart * 60 - 30) });
  }, [dayStart]);

  const timed = useMemo(() => events.filter((e) => !isLong(e)), [events]);
  const long = useMemo(() => events.filter(isLong), [events]);
  const placed = useMemo(
    () =>
      days.map((d) =>
        layoutDay(
          timed.filter((e) => touches(e, d)),
          d,
        ),
      ),
    [timed, days],
  );

  const pointAt = (e: React.PointerEvent) => {
    const box = grid.current!.getBoundingClientRect();
    const column = Math.floor(((e.clientX - box.left) / box.width) * days.length);
    return {
      column: Math.max(0, Math.min(days.length - 1, column)),
      minutes: Math.max(0, Math.min(1440, ((e.clientY - box.top) / HOUR_PX) * 60)),
    };
  };
  const begin = (e: React.PointerEvent, kind: Drag["kind"], event: Occurrence | null) => {
    // A finger scrolls, and opens what it touches.
    if (e.button !== 0 || e.pointerType === "touch") return;
    // From an event up to the grid under it, or from what opens over them: already taken care of.
    // The press itself must go on, or what is open would not know it has to close.
    if (taken.current === e.nativeEvent || !grid.current!.contains(e.target as Node)) return;
    taken.current = e.nativeEvent;
    if (event && !event.editable) return;
    down.current = { x: e.clientX, y: e.clientY, moved: false };
    const at = pointAt(e);
    setDrag({ kind, event, from: at, to: at });
    // All moves reach the grid, wherever the pointer goes.
    grid.current!.setPointerCapture(e.pointerId);
  };
  const onMove = (e: React.PointerEvent) => {
    const d = down.current;
    if (!d) return;
    if (!d.moved && Math.hypot(e.clientX - d.x, e.clientY - d.y) < 4) return;
    d.moved = true;
    const box = scroll.current!.getBoundingClientRect();
    if (e.clientY < box.top + 24) scroll.current!.scrollBy({ top: -12 });
    else if (e.clientY > box.bottom - 24) scroll.current!.scrollBy({ top: 12 });
    const to = pointAt(e);
    setDrag((old) => old && { ...old, to });
  };
  const onUp = () => {
    const moved = down.current?.moved;
    down.current = null;
    setDrag(null);
    if (!drag) return;
    if (!moved) {
      // The pointer was captured, so the click did not reach the event.
      if (drag.event && drag.kind !== "create") {
        const id = `${keyOfEvent(drag.event)}@${days[drag.from.column]!.getTime()}`;
        useCalendar.getState().setOpen(id);
      }
      return;
    }
    const { start, end } = result(drag, days);
    if (drag.event) void actions.reschedule(drag.event, start, end);
    else useCalendar.getState().startNew({ start, end, allDay: false });
  };

  // What the drag would do, or the event being written.
  const ghost =
    drag && (drag.to.minutes !== drag.from.minutes || drag.to.column !== drag.from.column)
      ? { ...result(drag, days), event: drag.event }
      : editor?.kind === "new" && !editor.allDay
        ? { start: editor.start, end: editor.end, event: null }
        : null;
  const moving = drag?.event && ghost ? keyOfEvent(drag.event) : null;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 border-b pr-[var(--scrollbar,0px)]">
        <div className="flex w-14 shrink-0 items-end justify-end pr-2 pb-1.5 text-2xs text-muted-foreground tabular">
          {weekNumbers && `S${weekNumber(days[0]!)}`}
        </div>
        {days.map((d) => (
          <button
            key={d.getTime()}
            type="button"
            onClick={() => onDay(d)}
            className="flex min-w-0 flex-1 items-center justify-center gap-1.5 pb-1.5 text-xs text-muted-foreground"
          >
            <span className="capitalize">{WEEKDAY.format(d)}</span>
            <span
              className={cn(
                "flex size-6 items-center justify-center rounded-full font-display text-sm font-semibold text-foreground tabular",
                sameDay(d, now) && "bg-primary text-primary-foreground",
              )}
            >
              {d.getDate()}
            </span>
          </button>
        ))}
      </div>
      <LongEvents days={days} events={long} calendars={calendars} now={now} />
      <div ref={scroll} className="min-h-0 flex-1 overflow-y-auto">
        <div className="flex" style={{ height: 24 * HOUR_PX }}>
          <div className="relative w-14 shrink-0">
            {Array.from({ length: 23 }, (_, i) => (
              <span
                key={i}
                className="absolute right-2 -translate-y-1/2 text-2xs text-muted-foreground tabular"
                style={{ top: (i + 1) * HOUR_PX }}
              >
                {String(i + 1).padStart(2, "0")}:00
              </span>
            ))}
          </div>
          <div
            ref={grid}
            data-time-grid
            className="relative flex min-w-0 flex-1 touch-none"
            style={{
              backgroundImage:
                "linear-gradient(to bottom, var(--border) 1px, transparent 1px), linear-gradient(to bottom, color-mix(in oklch, var(--border) 45%, transparent) 1px, transparent 1px)",
              backgroundSize: `100% ${HOUR_PX}px, 100% ${HOUR_PX / 2}px`,
            }}
            onPointerDownCapture={closing.note}
            onPointerDown={(e) => begin(e, "create", null)}
            onPointerMove={onMove}
            onPointerUp={onUp}
            onPointerCancel={() => {
              down.current = null;
              setDrag(null);
            }}
            onDoubleClick={(e) => {
              const target = e.target as Element;
              // What opens over the grid reaches it through React.
              if (target.closest("[data-event]") || !e.currentTarget.contains(target)) return;
              if (closing.just()) return;
              const at = pointAt(e as unknown as React.PointerEvent);
              const start = atMinutes(days[at.column]!, Math.floor(at.minutes / 30) * 30);
              useCalendar
                .getState()
                .startNew({ start, end: start + duration * MINUTE, allDay: false });
            }}
          >
            {days.map((d, column) => (
              <div key={d.getTime()} className="relative min-w-0 flex-1 border-l">
                {/* Outside working hours */}
                {[
                  [0, dayStart],
                  [dayEnd, 24],
                ].map(([a, b]) => (
                  <div
                    key={a}
                    className="pointer-events-none absolute inset-x-0 bg-canvas/45"
                    style={{ top: a! * HOUR_PX, height: (b! - a!) * HOUR_PX }}
                  />
                ))}
                {placed[column]!.map((p) => {
                  const key = keyOfEvent(p.event);
                  const id = `${key}@${d.getTime()}`;
                  const width = 100 / p.columns;
                  return (
                    <EventPopover
                      key={id}
                      id={id}
                      event={p.event}
                      day={d}
                      calendar={calendars.get(p.event.calendarId)}
                    >
                      <EventBlock
                        event={p.event}
                        calendar={calendars.get(p.event.calendarId)}
                        day={d}
                        past={p.event.end < now}
                        height={px(p.height) - 2}
                        className={cn(
                          p.event.editable && "cursor-grab",
                          moving === key && "opacity-40",
                        )}
                        style={{
                          top: px(p.top) + 1,
                          left: `calc(${p.column * width}% + 1px)`,
                          width: `calc(${width}% - 5px)`,
                        }}
                        onPointerDown={(e) => begin(e, "move", p.event)}
                        // From the keyboard, or when it cannot be moved.
                        onClick={() => useCalendar.getState().setOpen(id)}
                        onDoubleClick={() =>
                          p.event.editable &&
                          useCalendar
                            .getState()
                            .edit({ kind: "event", id: p.event.id, at: p.event.at })
                        }
                      >
                        {p.event.editable && (
                          <span
                            aria-hidden
                            className="absolute inset-x-0 bottom-0 h-1.5 cursor-ns-resize"
                            onPointerDown={(e) => begin(e, "resize", p.event)}
                          />
                        )}
                      </EventBlock>
                    </EventPopover>
                  );
                })}
                {ghost && <Ghost ghost={ghost} day={d} calendars={calendars} />}
                {sameDay(d, now) && (
                  <div
                    aria-hidden
                    className="pointer-events-none absolute inset-x-0 z-10 h-0.5 bg-destructive before:absolute before:-top-[3px] before:-left-1 before:size-2 before:rounded-full before:bg-destructive"
                    style={{ top: px(minutesOf(now)) - 1 }}
                  />
                )}
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}

function Ghost({
  ghost,
  day,
  calendars,
}: {
  ghost: { start: number; end: number; event: Occurrence | null };
  day: Date;
  calendars: Map<number, Calendar>;
}) {
  if (!touches({ ...ghost, allDay: false }, day)) return null;
  const top = ghost.start <= day.getTime() ? 0 : minutesOf(ghost.start);
  const end = ghost.end >= addDays(day, 1).getTime() ? 1440 : minutesOf(ghost.end);
  const color = (ghost.event && calendars.get(ghost.event.calendarId)?.color) || "var(--primary)";
  return (
    <div
      className="pointer-events-none absolute inset-x-0.5 z-20 overflow-hidden rounded-md px-2 py-1 text-xs font-medium shadow-float"
      style={{
        top: px(top),
        height: Math.max(18, px(end - top)),
        background: `color-mix(in oklab, ${color} 32%, var(--island))`,
        boxShadow: `inset 0 0 0 1.5px ${color}`,
      }}
    >
      <span className="block truncate">{ghost.event?.summary || "Nuovo evento"}</span>
      <span className="text-2xs tabular">{dayTimeText({ ...ghost, allDay: false }, day)}</span>
    </div>
  );
}

/** The strip on top: events that last whole days. */
function LongEvents({
  days,
  events,
  calendars,
  now,
}: {
  days: Date[];
  events: Occurrence[];
  calendars: Map<number, Calendar>;
  now: number;
}) {
  const bars = useMemo(() => layoutBars(events, days), [events, days]);
  const drag = useDayDrag();
  const lanes = Math.max(1, ...bars.map((b) => b.lane + 1));
  const width = 100 / days.length;
  return (
    <div className="flex max-h-32 shrink-0 overflow-y-auto border-b">
      <div className="w-14 shrink-0 pt-1.5 pr-2 text-right text-2xs leading-3 text-muted-foreground">
        tutto il giorno
      </div>
      <div className="relative flex min-w-0 flex-1" style={{ height: lanes * LINE + 6 }}>
        {days.map((d) => (
          <div
            key={d.getTime()}
            data-day={dateField(d)}
            {...drag.handlers(null)}
            className={cn("flex-1 touch-none border-l", drag.isTarget(d) && "bg-selection")}
          />
        ))}
        {bars.map((b) => {
          const id = `${keyOfEvent(b.event)}@strip`;
          const calendar = calendars.get(b.event.calendarId);
          return (
            <EventPopover key={id} id={id} event={b.event} calendar={calendar} side="bottom">
              <EventLine
                event={b.event}
                calendar={calendar}
                past={b.event.end < now}
                from={days[b.from]}
                to={days[b.to]}
                className={cn("absolute", drag.dragging === keyOfEvent(b.event) && "opacity-50")}
                style={{
                  top: b.lane * LINE + 3,
                  left: `calc(${b.from * width}% + 2px)`,
                  width: `calc(${(b.to - b.from + 1) * width}% - 5px)`,
                }}
                {...drag.handlers(b.event)}
                onClick={() => useCalendar.getState().setOpen(id)}
                onDoubleClick={() =>
                  b.event.editable &&
                  useCalendar.getState().edit({ kind: "event", id: b.event.id, at: b.event.at })
                }
              />
            </EventPopover>
          );
        })}
      </div>
    </div>
  );
}
