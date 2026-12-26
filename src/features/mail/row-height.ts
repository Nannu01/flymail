import { isPhone } from "@/lib/platform";
import type { Appearance } from "@/lib/settings-model";

import type { ThreadSummary } from "./types";

/** The words grow (`--text-scale` in globals.css), and fingers want more room around them. */
const PHONE_LINE = 22.6;

/** Row height is a pure function of the thread and the settings, so no DOM measuring is needed. */
export function rowHeight(t: Pick<ThreadSummary, "attachments">, a: Appearance): number {
  const compact = a.density === "compact";
  if (isPhone) {
    if (compact) return 52;
    const chips = a.showAttachmentChips && t.attachments.length > 0 ? 34 : 0;
    return Math.ceil(26 + PHONE_LINE * (2 + a.previewLines) + chips);
  }
  if (compact) return 40;
  const chips = a.showAttachmentChips && t.attachments.length > 0 ? 30 : 0;
  return 20 + 20 + 20 + a.previewLines * 20 + chips + 4;
}
