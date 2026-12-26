/** Around a list: scrolling past its beginning looks for new messages. */
import { ArrowDown, Loader2 } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { toast } from "sonner";

import type { CommandError } from "@/lib/bindings";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { useMailAccounts } from "./data";
import { ENOUGH, PullTracker, WHEEL_PAUSE } from "./pull";
import { trackpad } from "./trackpad";

/** Shorter than this it would look like nothing happened. */
const SHORTEST = 600;

export function PullToRefresh({
  scrollRef,
  accountId,
  enabled,
  children,
}: {
  scrollRef: RefObject<HTMLElement | null>;
  /** The account on screen; `null` for all of them. */
  accountId: number | null;
  enabled: boolean;
  children: ReactNode;
}) {
  const { accounts } = useMailAccounts();
  const moving = useRef<HTMLDivElement>(null);
  const mark = useRef<HTMLDivElement>(null);
  const [enough, setEnough] = useState(false);
  const [busy, setBusy] = useState(false);
  const latest = useRef({ accountId, accounts });
  useEffect(() => {
    latest.current = { accountId, accounts };
  });

  useEffect(() => {
    const el = scrollRef.current;
    if (!enabled || !el) return;
    const tracker = new PullTracker();
    let idle: ReturnType<typeof setTimeout> | undefined;
    let updating = false;
    const show = (offset: number, smooth: boolean) => {
      for (const [node, y] of [
        [moving.current, offset],
        [mark.current, offset / 2],
      ] as const) {
        if (!node) continue;
        node.style.transition = smooth ? "transform 220ms cubic-bezier(0.2, 0.8, 0.2, 1)" : "none";
        // No transform at rest: it would change what "fixed" means inside.
        node.style.transform = offset === 0 ? "" : `translateY(${y}px)`;
      }
      if (mark.current) mark.current.style.opacity = String(Math.min(1, offset / ENOUGH));
    };
    const update = async () => {
      updating = true;
      setBusy(true);
      show(ENOUGH, true);
      const about = latest.current;
      try {
        const [failed] = await Promise.all([
          api.mail.refresh(about.accountId),
          new Promise((r) => setTimeout(r, SHORTEST)),
        ]);
        const names = about.accounts.filter((a) => failed.includes(a.id)).map((a) => a.label);
        if (names.length > 0) toast.error(`Non aggiornato: ${names.join(", ")}`);
      } catch (e) {
        toast.error("Aggiornamento non riuscito", {
          description: (e as CommandError | undefined)?.message,
        });
      } finally {
        updating = false;
        setBusy(false);
        setEnough(false);
        show(0, true);
      }
    };
    const letGo = (cancelled = false) => {
      clearTimeout(idle);
      if (updating) return;
      const pulled = tracker.offset > 0;
      if (tracker.release() && !cancelled) void update();
      else if (pulled) {
        setEnough(false);
        show(0, true);
      }
    };
    const onWheel = (e: WheelEvent) => {
      if (updating || e.ctrlKey || e.defaultPrevented) return;
      const before = tracker.offset;
      const offset = tracker.turn({
        deltaX: e.deltaX,
        deltaY: e.deltaY,
        at: e.timeStamp,
        top: el.scrollTop <= 0,
        fingers: trackpad.fingers,
      });
      if (offset === before) return;
      show(offset, false);
      setEnough(tracker.enough);
      if (tracker.byWheel) {
        clearTimeout(idle);
        idle = setTimeout(letGo, WHEEL_PAUSE);
      }
    };
    const unsubscribe = trackpad.subscribe((f) => {
      if (f === "up" || f === "cancelled") letGo(f === "cancelled");
    });
    // A finger: the same as two on a trackpad.
    let finger: { x: number; y: number } | null = null;
    const onTouch = (e: TouchEvent) => {
      const t = e.touches.length === 1 ? e.touches[0]! : null;
      if (e.type === "touchstart") {
        finger = t && { x: t.clientX, y: t.clientY };
        return;
      }
      if (updating || !finger || !t) return;
      const offset = tracker.turn({
        deltaX: finger.x - t.clientX,
        deltaY: finger.y - t.clientY,
        at: e.timeStamp,
        top: el.scrollTop <= 0,
        fingers: "down",
      });
      finger = { x: t.clientX, y: t.clientY };
      if (offset === 0) return;
      // The list is being pulled, not scrolled.
      if (e.cancelable) e.preventDefault();
      show(offset, false);
      setEnough(tracker.enough);
    };
    const onLift = (e: TouchEvent) => {
      if (finger) letGo(e.type === "touchcancel");
      finger = null;
    };
    el.addEventListener("touchstart", onTouch, { passive: true });
    el.addEventListener("touchmove", onTouch, { passive: false });
    el.addEventListener("touchend", onLift);
    el.addEventListener("touchcancel", onLift);
    el.addEventListener("wheel", onWheel, { passive: true });
    return () => {
      clearTimeout(idle);
      unsubscribe();
      el.removeEventListener("touchstart", onTouch);
      el.removeEventListener("touchmove", onTouch);
      el.removeEventListener("touchend", onLift);
      el.removeEventListener("touchcancel", onLift);
      el.removeEventListener("wheel", onWheel);
    };
  }, [enabled, scrollRef]);

  return (
    <div className="relative min-h-0 flex-1 overflow-hidden">
      <div
        ref={mark}
        role={busy ? "status" : undefined}
        aria-hidden={!busy}
        className="absolute inset-x-0 -top-2.5 flex h-5 items-center justify-center gap-2 text-xs text-muted-foreground opacity-0"
      >
        {busy ? (
          <Loader2 className="size-3.5 animate-spin" />
        ) : (
          <ArrowDown
            className={cn("size-3.5 transition-transform", enough && "rotate-180 text-primary")}
          />
        )}
        {busy ? "Aggiorno…" : enough ? "Rilascia per aggiornare" : "Tira per aggiornare"}
      </div>
      <div ref={moving} className="h-full">
        {children}
      </div>
    </div>
  );
}
