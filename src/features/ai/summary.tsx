/** The summary of a message, between who wrote it and what it says (docs/UI_SPEC.md §5). */
import { useQuery } from "@tanstack/react-query";
import { Copy, RefreshCw, Sparkles, X } from "lucide-react";
import { motion } from "motion/react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { AI_NAME, aiError, linesOf, summaryKey, useAi } from "./data";
import { AiGate, Thinking } from "./gate";

export function Summary({ messageId, onClose }: { messageId: number; onClose: () => void }) {
  const ai = useAi();
  const engine = ai.status?.engine ?? "claude";
  const summary = useQuery({
    queryKey: summaryKey(messageId),
    queryFn: () => api.ai.summarize(messageId),
    enabled: ai.ready,
    // A message does not change: once is enough until the app closes.
    staleTime: Infinity,
    gcTime: Infinity,
    retry: false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
  const text = summary.data;
  const asking = summary.isFetching;

  return (
    <motion.section
      aria-label="Riassunto"
      initial={{ opacity: 0, y: -6 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.18 }}
      className="ml-[52px] flex min-w-0 flex-col gap-2 rounded-xl border border-agent/25 bg-agent/6 px-4 py-3 phone:ml-0"
    >
      <div className="flex items-center gap-1.5">
        <Sparkles className="size-4 text-agent" strokeWidth={1.9} />
        <h3 className="mr-auto text-sm font-semibold">Riassunto</h3>
        {text && !asking && (
          <>
            <Tool
              label="Copia il riassunto"
              icon={Copy}
              onClick={() =>
                void navigator.clipboard.writeText(text).then(() => toast("Riassunto copiato"))
              }
            />
            <Tool
              label="Rifai il riassunto"
              icon={RefreshCw}
              onClick={() => void summary.refetch()}
            />
          </>
        )}
        <Tool label="Chiudi il riassunto" icon={X} onClick={onClose} />
      </div>
      <AiGate ai={ai}>
        {asking ? (
          <Thinking label="Riassumo il messaggio" />
        ) : summary.isError ? (
          <div className="flex flex-col items-start gap-2 text-sm">
            <p className="text-destructive">{aiError(summary.error, engine)}</p>
            <Button size="xs" variant="outline" onClick={() => void summary.refetch()}>
              Riprova
            </Button>
          </div>
        ) : text ? (
          <>
            <div className="flex flex-col gap-1.5 text-sm leading-relaxed break-words select-text">
              {linesOf(text).map((l, i) => (
                <p key={i} className={cn(l.point && "flex gap-2")}>
                  {l.point && (
                    <span
                      aria-hidden
                      className="mt-[0.6em] size-1.5 shrink-0 rounded-full bg-agent"
                    />
                  )}
                  <span className="min-w-0">{l.text}</span>
                </p>
              ))}
            </div>
            <p className="text-2xs text-muted-foreground">
              Scritto da {AI_NAME[engine]}: può sbagliare, per le cose importanti leggi il
              messaggio.
            </p>
          </>
        ) : null}
      </AiGate>
    </motion.section>
  );
}

function Tool({
  label,
  icon: Icon,
  onClick,
}: {
  label: string;
  icon: typeof Copy;
  onClick: () => void;
}) {
  return (
    <Button
      variant="ghost"
      size="icon-xs"
      className="text-muted-foreground"
      aria-label={label}
      title={label}
      onClick={onClick}
    >
      <Icon />
    </Button>
  );
}
