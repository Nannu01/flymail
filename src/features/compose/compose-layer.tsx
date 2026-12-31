/** Places the messages being written over the main area: movable windows, full screen, pills
 * (docs/UI_SPEC.md §8.1). They never block the rest of the app. */
import { useQueryClient } from "@tanstack/react-query";
import { SquarePen, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { useBack } from "@/lib/phone";
import { isPhone } from "@/lib/platform";
import { useSettings } from "@/lib/settings";
import { cn } from "@/lib/utils";

import { Composer } from "./composer";
import { composeKeys } from "./data";
import { closers, setOpenFullScreen, useCompose, type ComposeWindow } from "./store";

type Rect = { x: number; y: number; w: number; h: number };
const MIN = { w: 480, h: 380 };
const GAP = 16;

/** Keeps the whole window inside the area. */
function clamp(r: Rect, area: { w: number; h: number }): Rect {
  const w = Math.min(Math.max(r.w, MIN.w), area.w);
  const h = Math.min(Math.max(r.h, MIN.h), area.h);
  return {
    w,
    h,
    x: Math.min(Math.max(r.x, 0), Math.max(area.w - w, 0)),
    y: Math.min(Math.max(r.y, 0), Math.max(area.h - h, 0)),
  };
}

export function ComposeLayer() {
  const windows = useCompose((s) => s.windows);
  const revision = useCompose((s) => s.revision);
  const client = useQueryClient();
  const { fullScreen } = useSettings().compose;
  const layer = useRef<HTMLDivElement>(null);
  const [area, setArea] = useState({ w: 0, h: 0 });

  useEffect(() => setOpenFullScreen(fullScreen), [fullScreen]);
  useEffect(() => {
    if (revision > 0) void client.invalidateQueries({ queryKey: composeKeys.drafts });
  }, [revision, client]);
  useEffect(() => {
    const el = layer.current;
    if (!el) return;
    const observer = new ResizeObserver(() => setArea({ w: el.clientWidth, h: el.clientHeight }));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const pills = windows.filter((w) => w.view === "pill");
  return (
    <div ref={layer} className="pointer-events-none absolute inset-0 z-30">
      {area.w > 0 &&
        windows.map((w, i) => <Frame key={w.draft.id} window={w} area={area} index={i} />)}
      {pills.length > 0 && (
        <div
          aria-label="Bozze ridotte"
          className="absolute right-3 bottom-3 z-[999] flex max-w-full flex-wrap justify-end gap-2 phone:right-22 phone:bottom-[calc(var(--inset-bottom)+5rem)] phone:left-3 phone:justify-start"
        >
          {pills.map((w) => (
            <Pill key={w.draft.id} window={w} />
          ))}
        </div>
      )}
    </div>
  );
}

const EDGES = {
  n: "-top-1 inset-x-3 h-2 cursor-ns-resize",
  s: "-bottom-1 inset-x-3 h-2 cursor-ns-resize",
  w: "-left-1 inset-y-3 w-2 cursor-ew-resize",
  e: "-right-1 inset-y-3 w-2 cursor-ew-resize",
  nw: "-top-1 -left-1 size-4 cursor-nwse-resize",
  ne: "-top-1 -right-1 size-4 cursor-nesw-resize",
  sw: "-bottom-1 -left-1 size-4 cursor-nesw-resize",
  se: "-right-1 -bottom-1 size-4 cursor-nwse-resize",
};

function Frame({
  window: w,
  area,
  index,
}: {
  window: ComposeWindow;
  area: { w: number; h: number };
  index: number;
}) {
  const raise = useCompose((s) => s.raise);
  const [rect, setRect] = useState<Rect>(() => {
    const size = { w: Math.min(720, area.w - 2 * GAP), h: Math.min(640, area.h - 2 * GAP) };
    // A second window does not hide the first one's title bar.
    const shift = (index % 5) * 32;
    return { ...size, x: area.w - size.w - GAP - shift, y: area.h - size.h - GAP - shift };
  });
  const shown = clamp(rect, area);

  /** Follows the pointer; `edges` are the sides that move, all four to drag the window. */
  const drag = (e: React.PointerEvent, edges: string | null) => {
    if (e.button !== 0) return;
    if (edges === null) {
      const el = e.target as Element;
      if (!el.closest("[data-compose-handle]") || el.closest("button")) return;
    }
    const start = { x: e.clientX, y: e.clientY, rect: shown };
    const move = (ev: PointerEvent) => {
      const dx = ev.clientX - start.x;
      const dy = ev.clientY - start.y;
      const r = { ...start.rect };
      if (edges === null) {
        r.x += dx;
        r.y += dy;
      } else {
        if (edges.includes("e")) r.w = Math.max(MIN.w, r.w + dx);
        if (edges.includes("s")) r.h = Math.max(MIN.h, r.h + dy);
        if (edges.includes("w")) {
          const width = Math.max(MIN.w, r.w - Math.max(dx, -r.x));
          r.x += r.w - width;
          r.w = width;
        }
        if (edges.includes("n")) {
          const height = Math.max(MIN.h, r.h - Math.max(dy, -r.y));
          r.y += r.h - height;
          r.h = height;
        }
      }
      setRect(clamp(r, area));
    };
    const stop = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", stop);
      window.removeEventListener("pointercancel", stop);
      document.body.classList.remove("compose-dragging");
    };
    // Over the message frame the pointer events would go to its document.
    document.body.classList.add("compose-dragging");
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", stop);
    window.addEventListener("pointercancel", stop);
  };

  const full = isPhone || w.view === "full";
  useBack(isPhone && w.view !== "pill", () => closers.get(w.draft.id)?.());
  return (
    <section
      role="dialog"
      aria-label={w.draft.mode === "new" ? "Nuovo messaggio" : "Risposta"}
      data-composer
      // A click anywhere on the window gives it the keyboard.
      tabIndex={-1}
      hidden={w.view === "pill"}
      onPointerDownCapture={() => raise(w.draft.id)}
      onPointerDown={(e) => !full && drag(e, null)}
      className={cn(
        "pointer-events-auto absolute rounded-island border bg-popover shadow-2xl outline-none phone:rounded-none phone:border-0 phone:pt-[var(--inset-top)] phone:pr-[var(--inset-right)] phone:pb-[var(--inset-bottom)] phone:pl-[var(--inset-left)]",
        w.view === "pill" && "hidden",
      )}
      style={{
        zIndex: w.z,
        ...(full ? { inset: 0 } : { left: shown.x, top: shown.y, width: shown.w, height: shown.h }),
      }}
    >
      <div className="h-full overflow-hidden rounded-island">
        <Composer window={w} />
      </div>
      {!full &&
        Object.entries(EDGES).map(([edge, place]) => (
          <div
            key={edge}
            aria-hidden
            className={cn("absolute", place)}
            onPointerDown={(e) => {
              e.stopPropagation();
              e.preventDefault();
              drag(e, edge);
            }}
          />
        ))}
    </section>
  );
}

function Pill({ window: w }: { window: ComposeWindow }) {
  const setView = useCompose((s) => s.setView);
  return (
    <div className="pointer-events-auto flex h-10 max-w-64 items-center rounded-full border bg-popover pr-1 shadow-lg">
      <button
        onClick={() => setView(w.draft.id, w.open)}
        className="flex h-full min-w-0 items-center gap-2 rounded-l-full pr-2 pl-4 text-sm hover:bg-hover"
      >
        <SquarePen className="size-4 shrink-0 text-muted-foreground" strokeWidth={1.75} />
        <span className="truncate">{w.subject.trim() || "Nuovo messaggio"}</span>
      </button>
      <button
        aria-label="Chiudi la bozza"
        onClick={() => closers.get(w.draft.id)?.(true)}
        className="flex size-7 shrink-0 items-center justify-center rounded-full text-muted-foreground hover:bg-hover hover:text-foreground"
      >
        <X className="size-3.5" />
      </button>
    </div>
  );
}
