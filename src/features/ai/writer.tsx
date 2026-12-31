/** Help with the message being written (docs/UI_SPEC.md §8). Nothing changes until the user
 * takes what was proposed. */
import { useMutation } from "@tanstack/react-query";
import {
  ArrowUp,
  Briefcase,
  Check,
  Scissors,
  Smile,
  SpellCheck2,
  Undo2,
  RefreshCw,
  WandSparkles,
  X,
  type LucideIcon,
} from "lucide-react";
import { motion } from "motion/react";
import { useState } from "react";

import { Button } from "@/components/ui/button";
import { GrowingTextarea } from "@/components/ui/growing-textarea";
import type { AiDraft_Serialize as AiDraft, AiTask } from "@/lib/bindings";

import { useAi } from "./data";
import { AiGate, Problem, Thinking } from "./gate";
import { AiBox, AiButton, AiPill, AiTool } from "./spark";

const CHANGES: { task: AiTask; label: string; icon: LucideIcon }[] = [
  { task: "improve", label: "Migliora", icon: WandSparkles },
  { task: "shorten", label: "Accorcia", icon: Scissors },
  { task: "correct", label: "Correggi", icon: SpellCheck2 },
  { task: "formal", label: "Più formale", icon: Briefcase },
  { task: "friendly", label: "Più cordiale", icon: Smile },
];

/** The keyboard of a phone opens after the focus and takes half of the screen. */
function keepInView(box: HTMLTextAreaElement | null) {
  if (!box) return;
  const show = () => {
    if (document.activeElement === box) box.scrollIntoView({ block: "center" });
  };
  window.addEventListener("resize", show);
  return () => window.removeEventListener("resize", show);
}

export function Writer({
  reply,
  written,
  onAsk,
  onUse,
  onClose,
}: {
  reply: boolean;
  /** The user has already written something. */
  written: boolean;
  onAsk: (task: AiTask, wish: string) => Promise<AiDraft>;
  onUse: (draft: AiDraft) => void;
  onClose: () => void;
}) {
  const ai = useAi();
  const [wish, setWish] = useState("");
  const ask = useMutation({
    mutationFn: (a: { task: AiTask; wish: string }) => onAsk(a.task, a.wish),
  });
  const write = () => wish.trim() && ask.mutate({ task: "write", wish: wish.trim() });

  return (
    <motion.div
      initial={{ opacity: 0, y: -8, scale: 0.985 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      transition={{ type: "spring", duration: 0.4, bounce: 0.18 }}
    >
      <AiBox
        data-ai-writer
        title="Scrivi con AI"
        busy={ask.isPending}
        tools={<AiTool label="Chiudi l'aiuto" icon={X} onClick={onClose} />}
        onKeyDown={(e) => {
          if (e.key !== "Escape") return;
          e.preventDefault();
          onClose();
        }}
      >
        <AiGate ai={ai}>
          {ask.isPending ? (
            <Thinking label="Scrivo una proposta" />
          ) : ask.data ? (
            <>
              <div className="max-h-52 overflow-y-auto rounded-lg border bg-island px-3 py-2 text-sm leading-relaxed break-words whitespace-pre-line select-text phone:max-h-44">
                {ask.data.subject && <p className="mb-2 font-semibold">{ask.data.subject}</p>}
                {ask.data.text}
              </div>
              <div className="flex flex-wrap items-center gap-1.5">
                <AiButton size="sm" onClick={() => onUse(ask.data)}>
                  <Check /> {written ? "Sostituisci il testo" : "Usa questo testo"}
                </AiButton>
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => ask.variables && ask.mutate(ask.variables)}
                >
                  <RefreshCw /> Riprova
                </Button>
                <Button size="sm" variant="ghost" onClick={() => ask.reset()}>
                  <Undo2 /> Indietro
                </Button>
              </div>
            </>
          ) : (
            <>
              {ask.isError && (
                <Problem
                  error={ask.error}
                  ai={ai}
                  onRetry={() => ask.variables && ask.mutate(ask.variables)}
                />
              )}
              <div className="flex items-end gap-2 rounded-xl border bg-island p-1.5 focus-within:border-ai/60 focus-within:ring-[3px] focus-within:ring-ai/15">
                <GrowingTextarea
                  ref={keepInView}
                  autoFocus
                  rows={2}
                  value={wish}
                  aria-label="Che cosa vuoi scrivere"
                  placeholder={
                    reply
                      ? "Es.: ringrazia e proponi giovedì alle 15"
                      : "Es.: chiedi al professore se l'appello è confermato"
                  }
                  onChange={(e) => setWish(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
                    e.preventDefault();
                    write();
                  }}
                  className="max-h-[min(16rem,34vh)] min-h-12 min-w-0 flex-1 resize-none bg-transparent px-1.5 py-1 text-sm outline-none placeholder:text-muted-foreground"
                />
                <AiButton
                  size="icon-sm"
                  aria-label="Scrivi"
                  disabled={!wish.trim()}
                  onClick={write}
                >
                  <ArrowUp />
                </AiButton>
              </div>
              {written && (
                <div
                  className="flex flex-wrap gap-1.5"
                  aria-label="Cambia il testo che hai scritto"
                >
                  {CHANGES.map((c) => (
                    <AiPill
                      key={c.task}
                      icon={c.icon}
                      onClick={() => ask.mutate({ task: c.task, wish: "" })}
                    >
                      {c.label}
                    </AiPill>
                  ))}
                </div>
              )}
            </>
          )}
        </AiGate>
      </AiBox>
    </motion.div>
  );
}
