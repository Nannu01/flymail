/** The programs Flymail connects on its own. */
import { MessageSquareText, SquareTerminal, type LucideIcon } from "lucide-react";

import type { AgentClient, AgentProfile_Serialize, ClientStatus_Serialize } from "@/lib/bindings";

export const CLIENTS: Record<AgentClient, { name: string; hint: string; icon: LucideIcon }> = {
  claudeDesktop: {
    name: "Claude Desktop",
    hint: "L'app di Claude per il computer.",
    icon: MessageSquareText,
  },
  claudeCode: {
    name: "Claude Code",
    hint: "Claude nel terminale o nell'editor.",
    icon: SquareTerminal,
  },
};

/** How the connection stands, from the configuration to the first thing done. */
export function linkState(status: ClientStatus_Serialize | undefined, p?: AgentProfile_Serialize) {
  const linked = status?.linked === true;
  return {
    linked,
    /** The program knows about Flymail but was not started again. */
    waiting: linked && !p?.seen,
    open: p?.seen?.open === true,
    came: p?.seen !== null && p?.seen !== undefined,
    did: p?.seen?.did ?? null,
  };
}
