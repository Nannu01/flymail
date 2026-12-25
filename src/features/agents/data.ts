/** Queries, events and shared state of the agents. */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect } from "react";
import { toast } from "sonner";
import { create } from "zustand";

import { invalidateMail } from "@/features/mail/data";
import { useMail } from "@/features/mail/store";
import { api, isTauri } from "@/lib/tauri";

export const agentKeys = {
  profiles: ["agents", "profiles"] as const,
  approvals: ["agents", "approvals"] as const,
  activity: ["agents", "activity"] as const,
  server: ["agents", "server"] as const,
  clients: ["agents", "clients"] as const,
};

export const useProfiles = () =>
  useQuery({ queryKey: agentKeys.profiles, queryFn: api.agents.profiles });
export const useApprovals = () =>
  useQuery({ queryKey: agentKeys.approvals, queryFn: api.agents.approvals }).data ?? [];
/** The programs Flymail can connect by itself. `live` follows them while they open and close. */
export const useClients = (live = false) =>
  useQuery({
    queryKey: agentKeys.clients,
    queryFn: api.agents.clients,
    refetchInterval: live ? 2500 : false,
  }).data;
export const useServer = () =>
  useQuery({ queryKey: agentKeys.server, queryFn: api.agents.server }).data;

export interface Working {
  profile: string;
  title: string;
  done: boolean;
}

interface AgentsUi {
  /** What an agent is doing, or did a moment ago. */
  working: Working | null;
  /** Requests put aside with Esc: they wait in the sidebar. */
  aside: number[];
  setWorking: (w: Working | null) => void;
  setAside: (ids: number[]) => void;
}

export const useAgentsUi = create<AgentsUi>((set) => ({
  working: null,
  aside: [],
  setWorking: (working) => set({ working }),
  setAside: (aside) => set({ aside }),
}));

/** How long the sidebar remembers the last thing an agent did. */
const REMEMBER = 30_000;

/** Keeps approvals, activity and profiles up to date. */
export function useAgentEvents() {
  const client = useQueryClient();
  useEffect(() => {
    if (!isTauri) return;
    let disposed = false;
    let forget: ReturnType<typeof setTimeout> | undefined;
    const unlisten: (() => void)[] = [];
    void import("@tauri-apps/api/event").then(async ({ listen }) => {
      const subs = await Promise.all([
        listen("agent-approvals", () => {
          void client.invalidateQueries({ queryKey: agentKeys.approvals });
        }),
        listen<Working>("agent-activity", ({ payload }) => {
          useAgentsUi.getState().setWorking(payload);
          clearTimeout(forget);
          if (!payload.done) return;
          forget = setTimeout(() => useAgentsUi.getState().setWorking(null), REMEMBER);
          // Written down just after the call ends.
          setTimeout(() => void client.invalidateQueries({ queryKey: agentKeys.activity }), 200);
        }),
        listen("agent-clients", () => {
          void client.invalidateQueries({ queryKey: agentKeys.profiles });
          void client.invalidateQueries({ queryKey: agentKeys.clients });
        }),
        listen("agents-changed", () => {
          void client.invalidateQueries({ queryKey: ["agents"] });
        }),
      ]);
      if (disposed) subs.forEach((u) => u());
      else unlisten.push(...subs);
    });
    return () => {
      disposed = true;
      clearTimeout(forget);
      unlisten.forEach((u) => u());
    };
  }, [client]);
}

/** The emergency stop: at once, without asking. */
export function useStopAgents() {
  const client = useQueryClient();
  return useCallback(
    () =>
      void api.agents
        .stop()
        .then(() => {
          useAgentsUi.getState().setWorking(null);
          invalidateMail(client);
          void client.invalidateQueries({ queryKey: ["agents"] });
          toast.success("Agenti interrotti", {
            description: "Le richieste in attesa e gli invii non ancora partiti sono annullati.",
            action: {
              label: "Riattiva…",
              onClick: () => useMail.getState().setSettingsOpen(true, "agents"),
            },
          });
        })
        .catch(() => toast.error("Non sono riuscito a interrompere gli agenti")),
    [client],
  );
}
