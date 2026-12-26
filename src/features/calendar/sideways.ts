/** A finger moved sideways over a calendar: the next period, or the one before. */
import { useMemo, useRef } from "react";

const ENOUGH = 56;

export function useSideways(step: (by: 1 | -1) => void) {
  const from = useRef<{ x: number; y: number } | null>(null);
  const latest = useRef(step);
  // Read only when a finger leaves the glass.
  // eslint-disable-next-line react-hooks/refs
  latest.current = step;
  return useMemo(
    () => ({
      onTouchStart: (e: React.TouchEvent) => {
        const t = e.touches[0];
        from.current = e.touches.length === 1 && t ? { x: t.clientX, y: t.clientY } : null;
      },
      onTouchEnd: (e: React.TouchEvent) => {
        const [start, t] = [from.current, e.changedTouches[0]];
        from.current = null;
        if (!start || !t) return;
        const [dx, dy] = [t.clientX - start.x, t.clientY - start.y];
        if (Math.abs(dx) < ENOUGH || Math.abs(dx) < 2 * Math.abs(dy)) return;
        latest.current(dx < 0 ? 1 : -1);
      },
    }),
    [],
  );
}
