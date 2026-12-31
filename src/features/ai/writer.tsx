/** Help with the message being written (docs/UI_SPEC.md §8). Nothing changes until the user
 * takes what was proposed. */
import { useMutation } from "@tanstack/react-query";
import { ArrowUp, Check, RefreshCw, Sparkles, X } from "lucide-react";
import { useState } from "react";

import { Button } from "@/components/ui/button";
import type { AiDraft_Serialize as AiDraft, AiTask } from "@/lib/bindings";

import { AI_NAME, aiError, useAi } from "./data";
import { AiGate, Thinking } from "./gate";

const CHANGES: { task: AiTask; label: string }[] = [
  { task: "improve", label: "Migliora" },
  { task: "shorten", label: "Accorcia" },
  { task: "correct", label: "Correggi" },
  { task: "formal", label: "Più formale" },
  { task: "friendly", label: "Più cordiale" },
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
  const engine = ai.status?.engine ?? "claude";
  const [wish, setWish] = useState("");
  const ask = useMutation({
    mutationFn: (a: { task: AiTask; wish: string }) => onAsk(a.task, a.wish),
  });
  const write = () => wish.trim() && ask.mutate({ task: "write", wish: wish.trim() });

  return (
    <section
      data-ai-writer
      aria-label="Scrivi con AI"
      className="flex min-h-0 flex-col gap-2.5 rounded-xl border border-agent/25 bg-agent/6 p-3"
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.preventDefault();
        onClose();
      }}
    >
      <div className="flex items-center gap-1.5">
        <Sparkles className="size-4 text-agent" strokeWidth={1.9} />
        <h3 className="mr-auto text-sm font-semibold">Scrivi con {AI_NAME[engine]}</h3>
        <Button
          variant="ghost"
          size="icon-xs"
          className="text-muted-foreground"
          aria-label="Chiudi l'aiuto"
          title="Chiudi"
          onClick={onClose}
        >
          <X />
        </Button>
      </div>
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
              <Button size="sm" onClick={() => onUse(ask.data)}>
                <Check /> {written ? "Sostituisci il testo" : "Usa questo testo"}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                onClick={() => ask.variables && ask.mutate(ask.variables)}
              >
                <RefreshCw /> Riprova
              </Button>
              <Button size="sm" variant="ghost" onClick={() => ask.reset()}>
                Indietro
              </Button>
            </div>
          </>
        ) : (
          <>
            {ask.isError && (
              <p className="text-sm text-destructive">{aiError(ask.error, engine)}</p>
            )}
            <div className="flex items-end gap-2 rounded-lg border bg-island p-1.5 focus-within:border-ring">
              <textarea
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
                className="min-w-0 flex-1 resize-none bg-transparent px-1.5 py-1 text-sm outline-none placeholder:text-muted-foreground"
              />
              <Button size="icon-sm" aria-label="Scrivi" disabled={!wish.trim()} onClick={write}>
                <ArrowUp />
              </Button>
            </div>
            {written && (
              <div className="flex flex-wrap gap-1.5" aria-label="Cambia il testo che hai scritto">
                {CHANGES.map((c) => (
                  <Button
                    key={c.task}
                    size="xs"
                    variant="outline"
                    className="rounded-full phone:h-8 phone:px-3"
                    onClick={() => ask.mutate({ task: c.task, wish: "" })}
                  >
                    {c.label}
                  </Button>
                ))}
              </div>
            )}
          </>
        )}
      </AiGate>
    </section>
  );
}
