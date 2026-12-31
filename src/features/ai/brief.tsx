/** "Il punto della giornata": what matters, in a few lines, when the user asks. */
import { useQuery } from "@tanstack/react-query";
import {
  CalendarClock,
  Hourglass,
  Mail,
  RefreshCw,
  Reply,
  Sunrise,
  X,
  type LucideIcon,
} from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { create } from "zustand";

import type { PointKind_Serialize } from "@/lib/bindings";
import { api } from "@/lib/tauri";

import { briefKey, ONCE, useAi } from "./data";
import { AiGate, Problem, Thinking } from "./gate";
import { openRef, parseRef } from "./open";
import { AiBox, AiIcon, AiTool } from "./spark";

const ICONS: Record<PointKind_Serialize, LucideIcon> = {
  reply: Reply,
  deadline: Hourglass,
  event: CalendarClock,
  mail: Mail,
};

/** The day whose brief is on screen: it stays while the user goes around the app. */
const useAsked = create<{ day: number | null }>(() => ({ day: null }));

export function BriefButton({ day }: { day: number }) {
  const ai = useAi();
  const open = useAsked((s) => s.day === day);
  if (!ai.shown) return null;
  return (
    <button
      type="button"
      aria-expanded={open}
      onClick={() => useAsked.setState({ day: open ? null : day })}
      className="ai-box flex h-9 items-center justify-center gap-2 rounded-full px-4 text-sm font-medium transition-[scale,box-shadow] outline-none hover:shadow-[0_8px_22px_-12px_var(--ai-a)] focus-visible:ring-[3px] focus-visible:ring-ai/40 active:scale-[0.97] phone:h-11 phone:w-full"
    >
      <AiIcon icon={Sunrise} /> Il punto della giornata
    </button>
  );
}

/** The answer, once asked. */
export function Brief({ day }: { day: number }) {
  const ai = useAi();
  const open = useAsked((s) => s.day === day);
  const brief = useQuery({
    queryKey: [...briefKey, day],
    queryFn: api.ai.brief,
    enabled: open && ai.ready,
    ...ONCE,
  });
  const busy = brief.isFetching;
  return (
    <AnimatePresence initial={false}>
      {ai.shown && open && (
        <motion.div
          initial={{ height: 0, opacity: 0, y: -10 }}
          animate={{ height: "auto", opacity: 1, y: 0 }}
          exit={{ height: 0, opacity: 0, y: -10 }}
          transition={{ type: "spring", duration: 0.45, bounce: 0 }}
          className="shrink-0 overflow-hidden rounded-2xl"
        >
          <AiBox
            title="Il punto della giornata"
            icon={Sunrise}
            busy={busy}
            tools={
              <>
                {brief.data !== undefined && !busy && (
                  <AiTool label="Aggiorna" icon={RefreshCw} onClick={() => void brief.refetch()} />
                )}
                <AiTool label="Chiudi" icon={X} onClick={() => useAsked.setState({ day: null })} />
              </>
            }
          >
            <AiGate ai={ai}>
              {busy ? (
                <Thinking label="Preparo il punto della giornata" />
              ) : brief.isError ? (
                <Problem error={brief.error} ai={ai} onRetry={() => void brief.refetch()} />
              ) : brief.data === null ? (
                <p className="text-sm text-muted-foreground">
                  Niente da leggere e niente in programma: giornata libera.
                </p>
              ) : (
                brief.data && (
                  <div className="flex flex-col gap-2.5">
                    <p className="text-sm leading-relaxed select-text">{brief.data.text}</p>
                    {brief.data.points.length > 0 && (
                      <ul className="grid gap-1.5 @2xl:grid-cols-2">
                        {brief.data.points.map((p, i) => {
                          const Icon = ICONS[p.kind] ?? Mail;
                          const ref = p.ref ? parseRef(p.ref) : null;
                          return (
                            <motion.li
                              key={i}
                              initial={{ opacity: 0, x: -8 }}
                              animate={{ opacity: 1, x: 0 }}
                              transition={{ delay: 0.08 + i * 0.06 }}
                            >
                              <button
                                type="button"
                                disabled={!ref}
                                onClick={() => ref && void openRef(ref)}
                                className="flex w-full items-center gap-2.5 rounded-xl bg-island/70 px-2.5 py-2 text-left text-sm ring-1 ring-border/60 enabled:hover:bg-hover"
                              >
                                <span className="ai-fill flex size-6 shrink-0 items-center justify-center rounded-lg">
                                  <Icon className="size-3.5" strokeWidth={2.2} />
                                </span>
                                {p.text}
                              </button>
                            </motion.li>
                          );
                        })}
                      </ul>
                    )}
                  </div>
                )
              )}
            </AiGate>
          </AiBox>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
