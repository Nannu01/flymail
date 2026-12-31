/** Dragging over days: moves an event, or picks the days of a new one. Cells carry `data-day`. */
import { useRef, useState } from "react";

import { useCalendarActions, type Occurrence } from "./data";
import { keyOfEvent, useCalendar } from "./store";
import { addDays, DAY, daysBetween, minutesOf, atMinutes, parseDateField, utcDay } from "./time";

function dayAt(x: number, y: number): Date | null {
  for (const el of document.elementsFromPoint(x, y)) {
    const day = (el as HTMLElement).dataset?.day;
    if (day) return parseDateField(day);
  }
  return null;
}

type Drag = { event: Occurrence | null; from: Date; to: Date };

/** The times of an event some calendar days later. */
export function movedBy(e: Occurrence, days: number): [number, number] {
  if (e.allDay) return [e.start + days * DAY, e.end + days * DAY];
  const start = atMinutes(addDays(new Date(e.start), days), minutesOf(e.start));
  return [start, start + e.end - e.start];
}

export function useDayDrag() {
  const [drag, setDrag] = useState<Drag | null>(null);
  const start = useRef<{ x: number; y: number; moved: boolean } | null>(null);
  const actions = useCalendarActions();

  const begin = (e: React.PointerEvent, event: Occurrence | null) => {
    // A finger scrolls, and opens what it touches.
    if (e.button !== 0 || e.pointerType === "touch") return;
    if (!e.currentTarget.contains(e.target as Node)) return;
    const day = dayAt(e.clientX, e.clientY);
    if (!day || (event && !event.editable)) return;
    start.current = { x: e.clientX, y: e.clientY, moved: false };
    setDrag({ event, from: day, to: day });
    // Without stopping the press: what is open must know that it has to close.
    e.currentTarget.setPointerCapture(e.pointerId);
  };
  const handlers = (event: Occurrence | null) => ({
    onPointerDown: (e: React.PointerEvent) => begin(e, event),
    onPointerMove: (e: React.PointerEvent) => {
      const s = start.current;
      if (!s) return;
      if (!s.moved && Math.hypot(e.clientX - s.x, e.clientY - s.y) < 5) return;
      s.moved = true;
      const day = dayAt(e.clientX, e.clientY);
      if (day) setDrag((d) => (d && d.to.getTime() !== day.getTime() ? { ...d, to: day } : d));
    },
    onPointerUp: () => {
      const s = start.current;
      start.current = null;
      setDrag(null);
      if (!s?.moved || !drag) return;
      const days = daysBetween(drag.from, drag.to);
      if (drag.event) {
        if (days !== 0) void actions.reschedule(drag.event, ...movedBy(drag.event, days));
        return;
      }
      const [first, last] = days < 0 ? [drag.to, drag.from] : [drag.from, drag.to];
      useCalendar
        .getState()
        .startNew({ start: utcDay(first), end: utcDay(last) + DAY, allDay: true });
    },
    onPointerCancel: () => {
      start.current = null;
      setDrag(null);
    },
  });

  return {
    handlers,
    /** The day is among those being picked, or where the event would land. */
    isTarget: (day: Date) => {
      if (!drag) return false;
      if (drag.event)
        return drag.to.getTime() !== drag.from.getTime() && day.getTime() === drag.to.getTime();
      const [a, b] = drag.from <= drag.to ? [drag.from, drag.to] : [drag.to, drag.from];
      return a.getTime() !== b.getTime() && a <= day && day <= b;
    },
    dragging: drag?.event ? keyOfEvent(drag.event) : null,
  };
}
