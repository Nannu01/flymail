/** What is missing before the AI can answer, and what to say when it did not. */
import { ChevronDown, Download, ExternalLink, Loader2, RefreshCw } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { useMail } from "@/features/mail/store";
import { useUpdateSettings } from "@/lib/settings";
import { openExternal } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { aiDetail, aiError, type Ai } from "./data";
import { AiButton } from "./spark";

const GUIDE = "https://code.claude.com/docs/en/setup";

export function AiGate({ ai, children }: { ai: Ai; children: React.ReactNode }) {
  const { setAi } = useUpdateSettings();
  const { status } = ai;
  if (!status) return null;
  if (ai.ready) return children;
  if (status.state === "missing")
    return status.engine === "nano" ? (
      <Ask text="Questo telefono non ha un'AI integrata che Flymail possa usare." />
    ) : (
      <Ask
        text="L'AI di Flymail usa Claude Code, il programma di Anthropic, collegato al tuo account Claude. Dopo averlo installato torna qui."
        action={
          <AiButton size="sm" onClick={() => openExternal(GUIDE)}>
            <ExternalLink /> Come si installa
          </AiButton>
        }
      />
    );
  if (status.state === "downloadable")
    return (
      <Ask
        text="L'AI lavora dentro il telefono: le tue email non escono da qui. Prima va scaricata, una volta sola; meglio con il Wi-Fi."
        action={
          <AiButton
            size="sm"
            onClick={() =>
              void ai.prepare().catch(() => toast.error("Il download non è partito. Riprova."))
            }
          >
            <Download /> Scarica
          </AiButton>
        }
      />
    );
  if (status.state === "downloading")
    return (
      <p className="flex items-center gap-2 text-sm text-muted-foreground tabular">
        <Loader2 className="size-4 animate-spin" /> Scarico l'AI del telefono…
        {status.megabytes !== null && ` ${status.megabytes.toLocaleString("it-IT")} MB`}
      </p>
    );
  return (
    <Ask
      text="Per rispondere, l'AI riceve i testi che servono (email, eventi, contatti) tramite Claude Code: vanno ad Anthropic e contano nei limiti del tuo piano. Succede solo quando la usi, o se scegli le funzioni automatiche nelle impostazioni."
      action={
        <AiButton size="sm" onClick={() => setAi({ claude: true })}>
          Va bene, usa l'AI
        </AiButton>
      }
    />
  );
}

function Ask({ text, action }: { text: string; action?: React.ReactNode }) {
  return (
    <div className="flex flex-col items-start gap-2.5">
      <p className="text-sm text-muted-foreground">{text}</p>
      {action}
    </div>
  );
}

/** Why there is no answer, with what the program really said for who wants to know. */
export function Problem({ error, ai, onRetry }: { error: unknown; ai: Ai; onRetry: () => void }) {
  const [open, setOpen] = useState(false);
  const detail = aiDetail(error);
  return (
    <div role="alert" className="flex flex-col items-start gap-2 text-sm">
      <p className="text-destructive">{aiError(error, ai.status?.engine ?? "claude")}</p>
      {open && detail && (
        <p className="max-w-full rounded-lg bg-hover px-2.5 py-1.5 font-mono text-xs break-words select-text">
          {detail}
        </p>
      )}
      <div className="flex flex-wrap gap-1.5">
        <Button size="xs" variant="outline" onClick={onRetry}>
          <RefreshCw /> Riprova
        </Button>
        {detail && (
          <Button size="xs" variant="ghost" aria-expanded={open} onClick={() => setOpen(!open)}>
            <ChevronDown className={cn("transition-transform", open && "rotate-180")} /> Dettagli
          </Button>
        )}
        {ai.status?.engine === "claude" && (
          <Button
            size="xs"
            variant="ghost"
            onClick={() => useMail.getState().setSettingsOpen(true, "ai", "Prova il collegamento")}
          >
            Controlla il collegamento
          </Button>
        )}
      </div>
    </div>
  );
}

/** Lines of light while the model thinks. */
export function Thinking({ label }: { label: string }) {
  return (
    <div role="status" aria-label={label} className="flex flex-col gap-2 py-1">
      {["w-11/12", "w-4/5", "w-3/5"].map((w, i) => (
        <div
          key={w}
          className={cn("ai-line h-2.5 rounded-full", w)}
          style={{ animationDelay: `${i * 0.18}s` }}
        />
      ))}
    </div>
  );
}
