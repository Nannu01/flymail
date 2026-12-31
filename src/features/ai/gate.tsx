/** What is missing before the AI can answer: a yes, a program, a download. */
import { Download, ExternalLink, Loader2 } from "lucide-react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { useUpdateSettings } from "@/lib/settings";
import { openExternal } from "@/lib/tauri";

import type { Ai } from "./data";

const GUIDE = "https://code.claude.com/docs/en/setup";

export function AiGate({ ai, children }: { ai: Ai; children: React.ReactNode }) {
  const { setAi } = useUpdateSettings();
  const { status } = ai;
  if (!status) return null;
  if (ai.ready) return children;
  if (status.state === "missing")
    return (
      <Ask
        text="Serve Claude Code, il programma di Anthropic, collegato al tuo account Claude. Dopo averlo installato torna qui."
        action={
          <Button size="sm" onClick={() => openExternal(GUIDE)}>
            <ExternalLink /> Come si installa
          </Button>
        }
      />
    );
  if (status.state === "downloadable")
    return (
      <Ask
        text="Gemini Nano lavora dentro il telefono: le tue email non escono da qui. Prima va scaricato, una volta sola; meglio con il Wi-Fi."
        action={
          <Button
            size="sm"
            onClick={() =>
              void ai.prepare().catch(() => toast.error("Il download non è partito. Riprova."))
            }
          >
            <Download /> Scarica
          </Button>
        }
      />
    );
  if (status.state === "downloading")
    return (
      <p className="flex items-center gap-2 text-sm text-muted-foreground tabular">
        <Loader2 className="size-4 animate-spin" /> Scarico Gemini Nano…
        {status.megabytes !== null && ` ${status.megabytes.toLocaleString("it-IT")} MB`}
      </p>
    );
  return (
    <Ask
      text="Risponde Claude, tramite Claude Code su questo computer. Il testo dell'email va ad Anthropic e conta nei limiti del tuo piano. Parte solo quando premi un pulsante."
      action={
        <Button size="sm" onClick={() => setAi({ claude: true })}>
          Va bene, usa Claude
        </Button>
      }
    />
  );
}

function Ask({ text, action }: { text: string; action: React.ReactNode }) {
  return (
    <div className="flex flex-col items-start gap-2.5">
      <p className="text-sm text-muted-foreground">{text}</p>
      {action}
    </div>
  );
}

/** Lines that shine while the model thinks. */
export function Thinking({ label }: { label: string }) {
  return (
    <div role="status" aria-label={label} className="flex flex-col gap-2 py-1">
      {["w-11/12", "w-4/5", "w-3/5"].map((w) => (
        <div key={w} className={`h-3 animate-pulse rounded-full bg-agent/20 ${w}`} />
      ))}
    </div>
  );
}
