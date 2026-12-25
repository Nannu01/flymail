/** What the agents are doing, at the bottom of the sidebar (docs/UI_SPEC.md §13). */
import { useQuery } from "@tanstack/react-query";
import { Bot, OctagonX } from "lucide-react";
import { useState } from "react";

import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { useMail } from "@/features/mail/store";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { agentKeys, useAgentsUi, useApprovals, useStopAgents } from "./data";
import { OUTCOMES } from "./levels";

export function AgentIndicator({ collapsed }: { collapsed: boolean }) {
  const working = useAgentsUi((s) => s.working);
  const setAside = useAgentsUi((s) => s.setAside);
  const waiting = useApprovals();
  const [open, setOpen] = useState(false);
  if (!working && waiting.length === 0 && !open) return null;

  const busy = working !== null && !working.done;
  const text =
    waiting.length > 0
      ? waiting.length === 1
        ? "Un agente aspetta te"
        : `${waiting.length} richieste in attesa`
      : working
        ? `${working.profile}: ${working.title.toLowerCase()}`
        : "Agenti";
  const trigger = (
    <button
      aria-label={text}
      title={collapsed ? text : undefined}
      // Requests put aside come back.
      onClick={waiting.length > 0 ? () => setAside([]) : undefined}
      className={cn(
        "flex h-8 items-center gap-2 rounded-full bg-primary/10 text-xs font-medium hover:bg-primary/15",
        collapsed ? "size-10 justify-center" : "w-full px-3",
        waiting.length > 0 && "bg-warning/15 hover:bg-warning/25",
      )}
    >
      <span className="relative shrink-0">
        <Bot
          className={cn("size-4", waiting.length > 0 ? "text-warning" : "text-primary")}
          strokeWidth={1.75}
        />
        {(busy || waiting.length > 0) && (
          <span
            className={cn(
              "absolute -top-0.5 -right-0.5 size-1.5 animate-pulse rounded-full",
              waiting.length > 0 ? "bg-warning" : "bg-primary",
            )}
          />
        )}
      </span>
      {!collapsed && <span className="truncate">{text}</span>}
    </button>
  );
  return (
    <div className={cn("px-3 pb-2", collapsed && "flex justify-center px-0")}>
      {waiting.length > 0 ? (
        trigger
      ) : (
        <Popover open={open} onOpenChange={setOpen}>
          <PopoverTrigger asChild>{trigger}</PopoverTrigger>
          <PopoverContent side="top" align="start" className="w-80 p-0">
            <Recent onLeave={() => setOpen(false)} />
          </PopoverContent>
        </Popover>
      )}
    </div>
  );
}

function Recent({ onLeave }: { onLeave: () => void }) {
  const stop = useStopAgents();
  const { data } = useQuery({
    queryKey: [...agentKeys.activity, "recent"],
    queryFn: () =>
      api.agents.activity({ profile: null, outcome: null, changesOnly: false, before: null }),
  });
  return (
    <div>
      <p className="px-4 pt-3 pb-1 text-xs font-medium text-muted-foreground">Ultime azioni</p>
      <ul className="px-4 pb-2 text-sm">
        {(data ?? []).slice(0, 5).map((c) => (
          <li key={c.id} className="flex items-center gap-2 py-1">
            <span
              className="size-1.5 shrink-0 rounded-full"
              style={{ background: OUTCOMES[c.outcome]?.tone }}
              title={OUTCOMES[c.outcome]?.label}
            />
            <span className="truncate">{c.title}</span>
            <span className="ml-auto shrink-0 text-xs text-muted-foreground">{c.profile}</span>
          </li>
        ))}
      </ul>
      <div className="flex gap-2 border-t p-2">
        <Button
          variant="ghost"
          size="sm"
          className="text-destructive hover:text-destructive"
          onClick={() => {
            onLeave();
            stop();
          }}
        >
          <OctagonX /> Interrompi tutti
        </Button>
        <Button
          variant="ghost"
          size="sm"
          className="ml-auto"
          onClick={() => {
            onLeave();
            useMail.getState().setSettingsOpen(true, "agents");
          }}
        >
          Vedi tutto
        </Button>
      </div>
    </div>
  );
}
