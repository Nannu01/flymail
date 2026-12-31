/** Which tool of the composer is open. */
import { useState } from "react";

/** On a phone the tools share what "Invia" leaves, whatever the size of the text. */
export const TOOL = "phone:min-w-0 phone:flex-1 phone:px-0 phone:has-[>svg]:px-0";

export type ToolName = "later" | "followUp" | "files" | "templates" | "signature";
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
