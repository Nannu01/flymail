/** The sidebar getting narrower or wider, with the rest of the window following it. */
import { animate } from "motion/react";
import { useLayoutEffect, useRef } from "react";

import { useSettings, useSidebarCollapsed } from "@/lib/settings";

import { SIDEBAR_NARROW, SIDEBAR_WIDE } from "./sidebar";

const still = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

/**
 * The window is laid out once, for the final width: then the rest only slides from where it was.
 * Animating the real width would lay out list and message again at each frame.
 */
export function useSidebarSlide() {
  const width = useSidebarCollapsed() ? SIDEBAR_NARROW : SIDEBAR_WIDE;
  const { reduceMotion } = useSettings().appearance;
  const nav = useRef<HTMLElement>(null);
  const main = useRef<HTMLElement>(null);
  /** Where it is now, also halfway through. */
  const at = useRef(width);

  useLayoutEffect(() => {
    const [bar, rest] = [nav.current, main.current];
    if (!bar || !rest || at.current === width) return;
    const place = (now: number) => {
      at.current = now;
      bar.style.width = `${now}px`;
      rest.style.transform = `translate3d(${now - width}px, 0, 0)`;
    };
    // Windows inside it are placed on the page again as soon as it stops.
    const rested = () => {
      at.current = width;
      bar.style.width = "";
      rest.style.transform = "";
    };
    if (reduceMotion || still()) return rested();
    place(at.current);
    const run = animate(at.current, width, {
      type: "spring",
      duration: 0.34,
      bounce: 0,
      onUpdate: place,
      onComplete: rested,
    });
    return () => run.stop();
  }, [width, reduceMotion]);

  return { width, nav, main };
}
