/** Three ways to answer a message, ready to be read again and sent (docs/UI_SPEC.md §5). */
import { useQuery } from "@tanstack/react-query";
import { MessageSquareReply, RefreshCw, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useState } from "react";

import { startCompose } from "@/features/compose/store";
import { api } from "@/lib/tauri";

import { ONCE, repliesKey, useAi } from "./data";
import { AiGate, Problem, Thinking } from "./gate";
import { AiBox, AiPill, AiTool } from "./spark";

export function QuickReplies({
  message,
  name,
}: {
  message: { id: number; receivedAt: number };
  /** Who signs. */
  name: string | null;
}) {
  const ai = useAi();
  const [open, setOpen] = useState(false);
  const replies = useQuery({
    queryKey: repliesKey(message.id),
    queryFn: () => api.ai.replies(message.id, name),
    enabled: open && ai.ready,
    ...ONCE,
  });
  if (!ai.shown) return null;
  return (
    <div className="ml-[52px] min-w-0 phone:ml-0">
      <AnimatePresence mode="wait" initial={false}>
        {!open ? (
          <motion.div key="ask" exit={{ opacity: 0, transition: { duration: 0.1 } }}>
            <AiPill icon={MessageSquareReply} onClick={() => setOpen(true)}>
              Risposte pronte
            </AiPill>
          </motion.div>
        ) : (
          <motion.div
            key="answers"
            initial={{ opacity: 0, y: 8 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, transition: { duration: 0.1 } }}
          >
            <AiBox
              title="Risposte pronte"
              icon={MessageSquareReply}
              busy={replies.isFetching}
              tools={
                <>
                  {replies.data && !replies.isFetching && (
                    <AiTool
                      label="Proponi altre risposte"
                      icon={RefreshCw}
                      onClick={() => void replies.refetch()}
                    />
                  )}
                  <AiTool label="Chiudi" icon={X} onClick={() => setOpen(false)} />
                </>
              }
            >
              <AiGate ai={ai}>
                {replies.isFetching ? (
                  <Thinking label="Preparo le risposte" />
                ) : replies.isError ? (
                  <Problem error={replies.error} ai={ai} onRetry={() => void replies.refetch()} />
                ) : (
                  <div className="grid grid-cols-[repeat(auto-fit,minmax(11rem,1fr))] gap-2">
                    {replies.data?.map((r, i) => (
                      <motion.button
                        key={`${i}${r.label}`}
                        type="button"
                        initial={{ opacity: 0, y: 10 }}
                        animate={{ opacity: 1, y: 0 }}
                        transition={{ type: "spring", duration: 0.4, bounce: 0.2, delay: i * 0.07 }}
                        whileTap={{ scale: 0.97 }}
                        onClick={() =>
                          void startCompose({ mode: "reply", source: message, text: r.text })
                        }
                        className="group flex min-w-0 flex-col gap-1 rounded-xl border bg-island p-3 text-left transition-[border-color,box-shadow] hover:border-ai/50 hover:shadow-[0_10px_24px_-16px_var(--ai-a)]"
                      >
                        <span className="text-sm font-semibold text-ai">{r.label}</span>
                        <span className="line-clamp-4 text-xs leading-relaxed text-muted-foreground">
                          {r.text.replace(/\n+/g, " ")}
                        </span>
                      </motion.button>
                    ))}
                  </div>
                )}
              </AiGate>
            </AiBox>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
