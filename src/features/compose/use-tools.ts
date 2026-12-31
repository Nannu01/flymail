/** Which tool of the composer is open. */
import { useState } from "react";

/** On a phone the tools share what "Invia" leaves, whatever the size of the text. */
export const TOOL = "phone:min-w-0 phone:flex-1 phone:px-0 phone:has-[>svg]:px-0";

/** In the color of the tool (`toneOf`) under the pointer and while its window is open; on a phone,
 * where there is no pointer, always. */
export const TOOL_TONE =
  "phone:text-(--tone) hover:bg-(--tone)/12 hover:text-(--tone) data-[state=open]:bg-(--tone)/12 data-[state=open]:text-(--tone) dark:hover:bg-(--tone)/16 dark:data-[state=open]:bg-(--tone)/16";

export type ToolName = "later" | "followUp" | "files" | "templates" | "signature";

const TONES: Record<ToolName, string> = {
  later: "var(--primary)",
  followUp: "var(--organize)",
  files: "var(--primary)",
  // As the drafts in the side bar: a text that waits to be used.
  templates: "var(--drafts)",
  signature: "var(--success)",
};
export const toneOf = (name: ToolName) => ({ "--tone": TONES[name] }) as React.CSSProperties;

/** Which window is open, and how a tool opens or closes its own. */
export type Tools = { open: ToolName | null; set: (name: ToolName, open: boolean) => void };

export function useTools(): Tools {
  const [open, setOpen] = useState<ToolName | null>(null);
  return {
    open,
    // The one that closes must not close the one that has just opened.
    set: (name, on) => setOpen((now) => (on ? name : now === name ? null : now)),
  };
}
