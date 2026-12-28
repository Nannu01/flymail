/** Settings → Updates: token, check and install (docs/SECURITY.md §7). */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { toast } from "sonner";

import type { CommandError, UpdateCheck_Serialize, UpdateInfo_Serialize } from "@/lib/bindings";
import { justUpdated } from "@/lib/release-notes";
import { useSettings } from "@/lib/settings";
import { api, isTauri } from "@/lib/tauri";

const INFO = ["update-info"] as const;
const CHECK = ["update-check"] as const;
const DAY = 24 * 60 * 60 * 1000;
/** Warn this many days before the GitHub token expires. */
export const EXPIRY_WARNING_DAYS = 14;

/** Parses GitHub's `github-authentication-token-expiration` value (`2027-06-01 12:00:00 UTC`). */
export function parseTokenExpiry(value: string | null | undefined): Date | null {
  if (!value) return null;
  const date = new Date(value.trim().replace(/ UTC$/, "Z").replace(" ", "T"));
  return Number.isNaN(date.getTime()) ? null : date;
}

/** Whole days left before the token expires (negative once expired), or null if unknown. */
export function daysUntilExpiry(value: string | null | undefined, now = new Date()): number | null {
  const date = parseTokenExpiry(value);
  return date ? Math.floor((date.getTime() - now.getTime()) / DAY) : null;
}

export function isCommandError(e: unknown): e is CommandError {
  return typeof e === "object" && e !== null && "kind" in e && "message" in e;
}

/** What to tell the user for each failure (never the raw message for token problems). */
export function updateErrorText(e: unknown): string {
  if (!isCommandError(e)) return "Errore imprevisto durante l'aggiornamento.";
  switch (e.kind) {
    case "updateNoToken":
      return "Serve un token GitHub per leggere le versioni dal repository privato.";
    case "updateBadToken":
      return "GitHub non accetta questo token: è scaduto, revocato o copiato male.";
    case "updateNoAccess":
      return "Il token non ha accesso al repository di Flymail. Controlla repository e permesso Contents: Read-only.";
    case "updateNoRelease":
      return "Nel repository non è ancora pubblicata nessuna versione.";
    case "updateForbidden":
      return "GitHub ha rifiutato la richiesta (troppe richieste o permesso mancante). Riprova tra qualche minuto.";
    case "updateNetwork":
      return "Impossibile raggiungere GitHub. Controlla la connessione e riprova.";
    case "updateSignature":
      return "La firma dell'aggiornamento non è valida: non è stato installato nulla.";
    case "keychain":
      return "Il portachiavi del sistema non risponde. Sbloccalo e riprova.";
    default:
      return `Aggiornamento non riuscito: ${e.message}`;
  }
}

export function useUpdateInfo() {
  return useQuery({ queryKey: INFO, queryFn: api.updates.info, staleTime: Infinity });
}

export function useUpdateCheck() {
  return useQuery<UpdateCheck_Serialize, CommandError>({
    queryKey: CHECK,
    queryFn: api.updates.check,
    enabled: false,
    retry: false,
    staleTime: Infinity,
  });
}

export function useSaveToken() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: api.updates.saveToken,
    onSuccess: (info) => {
      client.setQueryData(INFO, info);
      client.removeQueries({ queryKey: CHECK });
    },
  });
}

export function useRemoveToken() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: api.updates.removeToken,
    onSuccess: (info) => {
      client.setQueryData(INFO, info);
      client.removeQueries({ queryKey: CHECK });
    },
  });
}

/** The first time a new version runs, offers to read what changed. */
export function useWhatsNew(openUpdates: () => void, used: boolean | undefined) {
  const version = useUpdateInfo().data?.currentVersion;
  useEffect(() => {
    if (!version || used === undefined || !justUpdated(version, used)) return;
    toast.success(`Flymail è aggiornato alla ${version}`, {
      action: { label: "Vedi le novità", onClick: openUpdates },
      duration: 12_000,
    });
  }, [version, used, openUpdates]);
}

/**
 * Background check at startup (after 10 s) and every 24 h, if enabled and a token is saved.
 * It only announces the new version; installing needs a click in Settings.
 */
export function useAutoUpdateCheck(openUpdates: () => void) {
  const { autoCheck } = useSettings().updates;
  const info = useUpdateInfo();
  const client = useQueryClient();
  const enabled = isTauri && autoCheck && info.data?.tokenSaved === true;

  useEffect(() => {
    if (!enabled) return;
    let announced: string | null = null;
    let warnedExpiry = false;
    const run = async () => {
      try {
        const result = await client.fetchQuery({
          queryKey: CHECK,
          queryFn: api.updates.check,
          staleTime: 0,
        });
        const days = daysUntilExpiry(client.getQueryData<UpdateInfo_Serialize>(INFO)?.tokenExpires);
        if (!warnedExpiry && days !== null && days <= EXPIRY_WARNING_DAYS) {
          warnedExpiry = true;
          toast.warning("Il token GitHub per gli aggiornamenti sta per scadere", {
            description: "Creane uno nuovo e sostituiscilo nelle Impostazioni.",
            action: { label: "Apri", onClick: openUpdates },
            duration: 15_000,
          });
        }
        if (result.status === "available" && result.version !== announced) {
          announced = result.version;
          toast(`Flymail ${result.version} è disponibile`, {
            description: "Puoi installarla dalle Impostazioni: dati e account restano.",
            action: { label: "Vedi", onClick: openUpdates },
            duration: 15_000,
          });
        }
      } catch {
        // Errors are shown in Settings → Updates; a background check stays silent.
      }
    };
    const first = setTimeout(run, 10_000);
    const daily = setInterval(run, DAY);
    return () => {
      clearTimeout(first);
      clearInterval(daily);
    };
  }, [enabled, client, openUpdates]);
}
