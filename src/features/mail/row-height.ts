import type { Appearance } from "@/lib/settings-model";

import type { ThreadSummary } from "./types";

/** Row height is a pure function of the thread and the settings, so no DOM measuring is needed. */
export function rowHeight(t: Pick<ThreadSummary, "attachments">, a: Appearance): number {
  if (a.density === "compact") return 40;
  const chips = a.showAttachmentChips && t.attachments.length > 0 ? 30 : 0;
  return 20 + 20 + 20 + a.previewLines * 20 + chips + 4;
}
