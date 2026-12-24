/** Keeps the open conversation where it was when it stops matching the view: reading a
 * message in "Da leggere" must not make it jump away while it is being read. */
import { useState } from "react";

import { useMail } from "./store";
import type { ThreadSummary } from "./types";

type Held = { thread: ThreadSummary; index: number };

/**
 * - `keep`: the open conversation stays in this list once shown here;
 * - `hide`: it does not appear in this list (the read ones) while another one holds it;
 * - `off`: the list as it is.
 */
export function useSticky(threads: ThreadSummary[], mode: "keep" | "hide" | "off") {
  const selectedId = useMail((s) => s.selectedId);
  const [held, setHeld] = useState<Held | null>(null);
  const index = threads.findIndex((t) => t.id === selectedId);
  // Adjusting state while rendering is React's own pattern for values derived from the past.
  if (mode === "off") {
    if (held) setHeld(null);
    return threads;
  }
  if (held && held.thread.id !== selectedId) setHeld(null);
  if (mode === "keep") {
    if (index >= 0) {
      if (held?.index !== index || held.thread !== threads[index])
        setHeld({ thread: threads[index]!, index });
      return threads;
    }
    if (!held || held.thread.id !== selectedId) return threads;
    const out = [...threads];
    out.splice(Math.min(held.index, out.length), 0, { ...held.thread, unread: false });
    return out;
  }
  // Chosen here, among the read ones: it stays visible.
  const chosenHere = held?.thread.id === selectedId;
  if (index >= 0 && !chosenHere) {
    const shown = document.querySelector(`[data-thread-id="${selectedId}"]`);
    if (!shown || shown.closest("[data-inbox-section]")?.getAttribute("aria-label") === "Lette") {
      setHeld({ thread: threads[index]!, index });
      return threads;
    }
    return threads.filter((t) => t.id !== selectedId);
  }
  return threads;
}
