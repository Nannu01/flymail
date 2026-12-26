import { useQuery, useQueryClient } from "@tanstack/react-query";

import type { CommandError } from "@/lib/bindings";
import { api } from "@/lib/tauri";

const KEY = ["devices"] as const;

export function useDevices() {
  return useQuery({ queryKey: [...KEY, "status"], queryFn: api.devices.status }).data;
}

/** Accounts another device has and this one does not. */
export function useAccountsElsewhere() {
  const { data } = useQuery({ queryKey: [...KEY, "elsewhere"], queryFn: api.devices.elsewhere });
  return data ?? [];
}

export function useRefreshDevices() {
  const client = useQueryClient();
  return () => client.invalidateQueries({ queryKey: KEY });
}

/** What went wrong, in the words of the backend when it has some. */
export function deviceErrorText(e: unknown): string {
  const { kind, message } = (e ?? {}) as Partial<CommandError>;
  switch (kind) {
    case "keychain":
      return "Il portachiavi del sistema non ha risposto";
    case "databaseUnavailable":
    case "database":
      return "Il database non è disponibile";
    default:
      return message && message !== "timeout" ? message : "L'account non risponde: riprova";
  }
}
