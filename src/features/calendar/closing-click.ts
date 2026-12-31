import { useRef } from "react";

import { useCalendar } from "./store";

/** Longer than a double click. */
const AWHILE = 600;

/**
 * A click outside an open event only closes it: if a second one follows at once, it must not
 * create another event there.
 */
export function useClosingClick() {
  const last = useRef(-Infinity);
  return {
    /** Before anything reacts to the press. */
    note: () => {
      if (useCalendar.getState().open !== null) last.current = performance.now();
    },
    just: () => performance.now() - last.current < AWHILE,
  };
}
