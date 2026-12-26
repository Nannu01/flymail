/** On top of the Drafts folder: messages waiting to leave, refused, or not on Gmail yet. */
import { AlertTriangle, Clock, FileText } from "lucide-react";

import { Button } from "@/components/ui/button";
import { personOf } from "@/features/mail/types";

import { useDrafts } from "./data";
import { cancelSend, openDraft } from "./store";

const when = new Intl.DateTimeFormat("it-IT", {
  weekday: "short",
  day: "numeric",
  month: "short",
  hour: "2-digit",
  minute: "2-digit",
});

export function Outbox({ accountId }: { accountId: number | null }) {
  const drafts = useDrafts().filter(
    (d) =>
      (accountId === null || d.accountId === accountId) && (d.state !== "editing" || !d.synced),
  );
  if (drafts.length === 0) return null;
  return (
    <ul
      aria-label="Bozze su questo dispositivo"
      className="flex max-h-64 shrink-0 flex-col gap-0.5 overflow-y-auto border-b px-1.5 py-1.5"
    >
      {drafts.map((d) => {
        const waiting = d.state === "queued" || d.state === "sending";
        const failed = d.state === "failed";
        const Icon = failed ? AlertTriangle : waiting ? Clock : FileText;
        return (
          <li
            key={d.id}
            className="flex items-center gap-3 rounded-[10px] px-3 py-2 hover:bg-hover"
          >
            <Icon
              className={failed ? "size-4 text-destructive" : "size-4 text-muted-foreground"}
              strokeWidth={1.75}
            />
            <button
              className="min-w-0 flex-1 text-left"
              disabled={waiting}
              onClick={() => void openDraft(d.id)}
            >
              <span className="block truncate text-sm font-medium">
                {d.subject || "(nessun oggetto)"}
              </span>
              <span className="block truncate text-xs text-muted-foreground">
                {failed
                  ? `Non inviato: ${d.lastError ?? "il server l'ha rifiutato"}`
                  : waiting && d.sendAt !== null
                    ? `Parte ${when.format(d.sendAt)}`
                    : d.to.length > 0
                      ? `A ${d.to.map((a) => personOf(a).name).join(", ")}`
                      : "Nessun destinatario"}
              </span>
            </button>
            {waiting && (
              <Button size="xs" variant="ghost" onClick={() => void cancelSend(d.id)}>
                Annulla invio
              </Button>
            )}
          </li>
        );
      })}
    </ul>
  );
}
