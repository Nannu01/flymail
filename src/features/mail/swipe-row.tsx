/** A row that slides sideways to run an action (docs/UI_SPEC.md §4.3). */
import { Mail } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import type { SwipeAction } from "@/lib/bindings";
import type { Gestures } from "@/lib/settings-model";
import { cn } from "@/lib/utils";

import { SwipeTracker, type SwipeStage } from "./swipe";
import { actionFor, SWIPE_INFO } from "./swipe-actions";
import { trackpad } from "./trackpad";
import type { ThreadSummary } from "./types";

/** Actions after which the row slides out instead of coming back. */
const LEAVES: SwipeAction[] = ["archive", "trash", "spam"];

function describe(action: SwipeAction, t: ThreadSummary) {
  const info = SWIPE_INFO[action];
  if (action === "toggleRead")
    return t.unread ? { ...info, label: "Letto" } : { ...info, label: "Non letto", icon: Mail };
  if (action === "toggleStar" && t.starred) return { ...info, label: "Togli speciale" };
  return info;
}

/** Where the system does not say when the fingers leave the trackpad: this long without a
 * movement counts as letting go. */
const HELD_MS = 450;

/** Last vertical scroll of any list: its tail must not start a swipe on the row that slid
 * under the pointer. */
let scrolledAt = 0;

export function SwipeRow({
  thread,
  gestures,
  leavesOnArchive,
  onSwipe,
  children,
}: {
  thread: ThreadSummary;
  gestures: Gestures;
  /** Archiving takes the row away only from the inbox. */
  leavesOnArchive: boolean;
  onSwipe: (t: ThreadSummary, a: SwipeAction) => void;
  children: React.ReactNode;
}) {
  const row = useRef<HTMLDivElement>(null);
  const front = useRef<HTMLDivElement>(null);
  const [side, setSide] = useState<{ right: boolean; stage: SwipeStage } | null>(null);
  const latest = useRef({ thread, gestures, leavesOnArchive, onSwipe });
  useEffect(() => {
    latest.current = { thread, gestures, leavesOnArchive, onSwipe };
  });

  useEffect(() => {
    const el = row.current;
    const fg = front.current;
    if (!el || !fg || !gestures.enabled) return;
    let tracker: SwipeTracker | null = null;
    let state = { offset: 0, stage: "none" as SwipeStage };
    let idle: ReturnType<typeof setTimeout> | null = null;
    let pointer: { id: number; x: number; y: number } | null = null;

    const show = (s: typeof state) => {
      if (s.offset !== 0 && state.offset === 0) fg.style.transition = "none";
      state = s;
      fg.style.transform = s.offset === 0 ? "" : `translateX(${s.offset}px)`;
      const right = s.offset > 0;
      setSide((old) =>
        s.offset === 0
          ? null
          : old && old.right === right && old.stage === s.stage
            ? old
            : { right, stage: s.stage },
      );
    };
    const release = () => {
      const { thread: t, gestures: g, leavesOnArchive: out, onSwipe: act } = latest.current;
      const action = actionFor(g, state.offset > 0, state.stage);
      const leaves = LEAVES.includes(action) && (action !== "archive" || out);
      fg.style.transition = "transform 180ms cubic-bezier(0.2, 0.8, 0.2, 1)";
      if (leaves) {
        fg.style.transform = `translateX(${state.offset > 0 ? 105 : -105}%)`;
        setTimeout(() => act(t, action), 160);
        // If the row is still here later (undone, or refused), put it back.
        setTimeout(() => {
          if (!el.isConnected) return;
          show({ offset: 0, stage: "none" });
        }, 1200);
      } else {
        show({ offset: 0, stage: "none" });
        if (action !== "none") act(t, action);
      }
      state = { offset: 0, stage: "none" };
      tracker = null;
    };

    const stopWaiting = () => {
      if (idle) clearTimeout(idle);
      idle = null;
    };
    const letGo = () => {
      stopWaiting();
      if (pointer) return;
      if (tracker?.isSwipe) release();
      tracker = null;
    };
    // Nothing runs while the fingers are still there, however long they rest.
    const unsubscribe = trackpad.subscribe((fingers) => {
      if (fingers === "down") {
        stopWaiting();
        // A new gesture is not the tail of the last scroll.
        scrolledAt = 0;
        return;
      }
      if (fingers === "cancelled") state = { ...state, stage: "none" };
      letGo();
    });

    const onWheel = (e: WheelEvent) => {
      if (e.ctrlKey) return;
      if (trackpad.fingers === "up" || trackpad.fingers === "cancelled") {
        // Momentum: it moves the list, never a row.
        if (Math.abs(e.deltaX) > Math.abs(e.deltaY)) e.preventDefault();
        else scrolledAt = e.timeStamp;
        return;
      }
      if (trackpad.fingers === "unknown") {
        stopWaiting();
        idle = setTimeout(letGo, HELD_MS);
      }
      if (!tracker) {
        if (e.timeStamp - scrolledAt < 180) {
          if (Math.abs(e.deltaY) >= Math.abs(e.deltaX)) scrolledAt = e.timeStamp;
          return;
        }
        tracker = new SwipeTracker(el.clientWidth, latest.current.gestures.distance);
      }
      // The content follows the fingers.
      const guessing = trackpad.fingers === "unknown";
      const before = state;
      const next = tracker.move(-e.deltaX, -e.deltaY, guessing);
      if (tracker.isScroll) {
        scrolledAt = e.timeStamp;
        return;
      }
      if (!tracker.isSwipe) return;
      e.preventDefault();
      // What looks like momentum does not push the row any further.
      show(guessing && tracker.coasted ? { ...before, stage: next.stage } : next);
    };

    const onDown = (e: PointerEvent) => {
      const allowed =
        e.pointerType === "touch" || (e.pointerType === "mouse" && latest.current.gestures.mouse);
      if (!allowed || e.button !== 0) return;
      pointer = { id: e.pointerId, x: e.clientX, y: e.clientY };
      tracker = new SwipeTracker(el.clientWidth, latest.current.gestures.distance);
    };
    const onMove = (e: PointerEvent) => {
      if (!pointer || !tracker || e.pointerId !== pointer.id) return;
      const next = tracker.move(e.clientX - pointer.x, e.clientY - pointer.y);
      pointer = { id: pointer.id, x: e.clientX, y: e.clientY };
      if (!tracker.isSwipe) return;
      if (!el.hasPointerCapture(e.pointerId)) el.setPointerCapture(e.pointerId);
      show(next);
    };
    const onUp = (e: PointerEvent) => {
      if (!pointer || e.pointerId !== pointer.id) return;
      pointer = null;
      if (!tracker?.isSwipe) {
        tracker = null;
        return;
      }
      if (e.type === "pointercancel") state = { ...state, stage: "none" };
      release();
      // The click that follows is the end of the drag, not a choice.
      const swallow = (c: MouseEvent) => {
        c.stopPropagation();
        c.preventDefault();
      };
      el.addEventListener("click", swallow, { capture: true, once: true });
      setTimeout(() => el.removeEventListener("click", swallow, { capture: true }), 50);
    };

    el.addEventListener("wheel", onWheel, { passive: false });
    el.addEventListener("pointerdown", onDown);
    el.addEventListener("pointermove", onMove);
    el.addEventListener("pointerup", onUp);
    el.addEventListener("pointercancel", onUp);
    return () => {
      stopWaiting();
      unsubscribe();
      el.removeEventListener("wheel", onWheel);
      el.removeEventListener("pointerdown", onDown);
      el.removeEventListener("pointermove", onMove);
      el.removeEventListener("pointerup", onUp);
      el.removeEventListener("pointercancel", onUp);
    };
  }, [gestures.enabled]);

  // Before the short threshold: what a short swipe would do, still pale.
  const action =
    side && actionFor(gestures, side.right, side.stage === "none" ? "short" : side.stage);
  const info = action && describe(action, thread);
  const Icon = info?.icon;
  return (
    <div ref={row} className="relative h-full touch-pan-y overflow-hidden rounded-[10px]">
      {side && info && Icon && (
        <div
          aria-hidden
          className={cn(
            "absolute inset-0 flex items-center gap-2 px-5 text-sm font-medium text-white transition-[background-color,opacity] duration-100",
            side.right ? "justify-start" : "justify-end",
            side.stage === "none" && "opacity-45",
          )}
          style={{ background: info.color }}
        >
          <Icon
            className={cn("size-5 transition-transform", side.stage === "long" && "scale-125")}
            strokeWidth={2}
          />
          {side.stage !== "none" && info.label}
        </div>
      )}
      <div ref={front} className={cn("h-full", side && "rounded-[10px] bg-island")}>
        {children}
      </div>
    </div>
  );
}
