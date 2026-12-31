/** What the AI says of a message, between who wrote it and what it says: a summary, or its
 * translation (docs/UI_SPEC.md §5). */
import { useQuery } from "@tanstack/react-query";
import { Copy, Languages, RefreshCw, Sparkles, X } from "lucide-react";
import { motion } from "motion/react";
import { toast } from "sonner";

import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { linesOf, ONCE, summaryKey, translationKey, useAi } from "./data";
import { AiGate, Problem, Thinking } from "./gate";
import { AiBox, AiTool } from "./spark";

const KINDS = {
  summary: {
    title: "Riassunto",
    icon: Sparkles,
    busy: "Riassumo il messaggio",
    copied: "Riassunto copiato",
    key: summaryKey,
    ask: api.ai.summarize,
  },
  translation: {
    title: "Traduzione",
    icon: Languages,
    busy: "Traduco il messaggio",
    copied: "Traduzione copiata",
    key: translationKey,
    ask: api.ai.translate,
  },
};

export function Told({
  kind,
  messageId,
  onClose,
}: {
  kind: keyof typeof KINDS;
  messageId: number;
  onClose: () => void;
}) {
  const ai = useAi();
  const k = KINDS[kind];
  const answer = useQuery({
    queryKey: k.key(messageId),
    queryFn: () => k.ask(messageId),
    enabled: ai.ready,
    ...ONCE,
  });
  const text = answer.data;
  const asking = answer.isFetching;

  return (
    <motion.div
      initial={{ opacity: 0, y: -8, scale: 0.985 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, y: -6, transition: { duration: 0.12 } }}
      transition={{ type: "spring", duration: 0.4, bounce: 0.18 }}
      className="ml-[52px] min-w-0 phone:ml-0"
    >
      <AiBox
        title={k.title}
        icon={k.icon}
        busy={asking}
        tools={
          <>
            {text && !asking && (
              <>
                <AiTool
                  label="Copia"
                  icon={Copy}
                  onClick={() =>
                    void navigator.clipboard.writeText(text).then(() => toast(k.copied))
                  }
                />
                <AiTool label="Rifai" icon={RefreshCw} onClick={() => void answer.refetch()} />
              </>
            )}
            <AiTool label={`Chiudi: ${k.title.toLowerCase()}`} icon={X} onClick={onClose} />
          </>
        }
      >
        <AiGate ai={ai}>
          {asking ? (
            <Thinking label={k.busy} />
          ) : answer.isError ? (
            <Problem error={answer.error} ai={ai} onRetry={() => void answer.refetch()} />
          ) : text ? (
            <Lines text={text} whole={kind === "translation"} />
          ) : null}
        </AiGate>
      </AiBox>
    </motion.div>
  );
}

/** They come one after the other, as if they were being said. */
function Lines({ text, whole }: { text: string; whole: boolean }) {
  return (
    <div className="flex flex-col gap-1.5 text-sm leading-relaxed break-words select-text">
      {linesOf(text).map((l, i) => (
        <motion.p
          key={i}
          initial={{ opacity: 0, y: 4 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.25, delay: whole ? 0 : Math.min(i, 8) * 0.06 }}
          className={cn(l.point && "flex gap-2.5")}
        >
          {l.point && (
            <span
              aria-hidden
              className="mt-[0.55em] size-1.5 shrink-0 rounded-full"
              style={{ background: "var(--ai-lines)" }}
            />
          )}
          <span className="min-w-0">{l.text}</span>
        </motion.p>
      ))}
    </div>
  );
}
