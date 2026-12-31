import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { toast } from "sonner";

import { DEFAULT_SETTINGS, type Appearance, type AppSettings } from "@/lib/settings-model";
import { api } from "@/lib/tauri";

const KEY = ["settings"] as const;

/** Current settings; defaults until the first load completes (or if the database is down). */
export function useSettings(): AppSettings {
  const { data } = useQuery({ queryKey: KEY, queryFn: api.getSettings, staleTime: Infinity });
  return data ?? DEFAULT_SETTINGS;
}

/** The same, outside of components. */
export function currentSettings(client: QueryClient): AppSettings {
  return client.getQueryData<AppSettings>(KEY) ?? DEFAULT_SETTINGS;
}

/** Updates settings optimistically, then stores them; rolls back and warns on failure. */
export function useUpdateSettings() {
  const client = useQueryClient();
  const mutation = useMutation({
    mutationFn: api.saveSettings,
    onMutate: async (next: AppSettings) => {
      await client.cancelQueries({ queryKey: KEY });
      const previous = client.getQueryData<AppSettings>(KEY);
      client.setQueryData(KEY, next);
      return { previous };
    },
    onError: (_err, _next, ctx) => {
      if (ctx?.previous) client.setQueryData(KEY, ctx.previous);
      toast.error("Impossibile salvare le impostazioni");
    },
    onSuccess: (saved) => client.setQueryData(KEY, saved),
  });

  const current = () => currentSettings(client);
  return {
    setAppearance: (patch: Partial<Appearance>) =>
      mutation.mutate({ ...current(), appearance: { ...current().appearance, ...patch } }),
    setGeneral: (patch: Partial<AppSettings["general"]>) =>
      mutation.mutate({ ...current(), general: { ...current().general, ...patch } }),
    setHome: (patch: Partial<AppSettings["home"]>) =>
      mutation.mutate({ ...current(), home: { ...current().home, ...patch } }),
    setNotifications: (patch: Partial<AppSettings["notifications"]>) =>
      mutation.mutate({
        ...current(),
        notifications: { ...current().notifications, ...patch },
      }),
    setAgents: (patch: Partial<AppSettings["agents"]>) =>
      mutation.mutate(
        { ...current(), agents: { ...current().agents, ...patch } },
        // The server started or stopped.
        { onSettled: () => void client.invalidateQueries({ queryKey: ["agents", "server"] }) },
      ),
    setAi: (patch: Partial<AppSettings["ai"]>) =>
      mutation.mutate({ ...current(), ai: { ...current().ai, ...patch } }),
    setCalendar: (patch: Partial<AppSettings["calendar"]>) =>
      mutation.mutate({ ...current(), calendar: { ...current().calendar, ...patch } }),
    setContacts: (patch: Partial<AppSettings["contacts"]>) =>
      mutation.mutate({ ...current(), contacts: { ...current().contacts, ...patch } }),
    setInbox: (patch: Partial<AppSettings["inbox"]>) =>
      mutation.mutate({ ...current(), inbox: { ...current().inbox, ...patch } }),
    setPrivacy: (patch: Partial<AppSettings["privacy"]>) =>
      mutation.mutate({ ...current(), privacy: { ...current().privacy, ...patch } }),
    setGestures: (patch: Partial<AppSettings["gestures"]>) =>
      mutation.mutate({ ...current(), gestures: { ...current().gestures, ...patch } }),
    setCompose: (patch: Partial<AppSettings["compose"]>) =>
      mutation.mutate({ ...current(), compose: { ...current().compose, ...patch } }),
    setShortcuts: (custom: AppSettings["shortcuts"]["custom"]) =>
      mutation.mutate({ ...current(), shortcuts: { custom } }),
    setUpdates: (patch: Partial<AppSettings["updates"]>) =>
      mutation.mutate({ ...current(), updates: { ...current().updates, ...patch } }),
  };
}
