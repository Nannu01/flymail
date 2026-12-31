/** "Il punto della giornata": what matters, in a few lines, when the user asks. */
import { useQuery } from "@tanstack/react-query";
import {
  CalendarClock,
  ChevronDown,
  Hourglass,
  Mail,
  RefreshCw,
  Reply,
  Sunrise,
  type LucideIcon,
} from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useState } from "react";

import type { PointKind_Serialize } from "@/lib/bindings";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { briefKey, ONCE, useAi } from "./data";
import { AiGate, Problem, Thinking } from "./gate";
import { openRef, parseRef } from "./open";
import { AiBox, AiButton, AiTool } from "./spark";

const ICONS: Record<PointKind_Serialize, LucideIcon> = {
  reply: Reply,
  deadline: Hourglass,
  event: CalendarClock,
  mail: Mail,
};

export function Brief({ day }: { day: number }) {
  const ai = useAi();
  const [asked, setAsked] = useState(false);
  const [open, setOpen] = useState(true);
  const key = [...briefKey, day];
  const brief = useQuery({
    queryKey: key,
    queryFn: api.ai.brief,
    enabled: asked && ai.ready,
    ...ONCE,
  });
  if (!ai.shown) return null;
  const busy = brief.isFetching;
  const there = asked || brief.data !== undefined;
  return (
    <AiBox
      title="Il punto della giornata"
      icon={Sunrise}
      busy={busy}
      className="shrink-0"
      tools={
        !there ? (
          <AiButton size="sm" className="h-7 px-3 text-xs phone:h-9" onClick={() => setAsked(true)}>
            Fammi il punto
          </AiButton>
        ) : (
          brief.data !== undefined &&
          !busy && (
            <>
              <AiTool label="Aggiorna" icon={RefreshCw} onClick={() => void brief.refetch()} />
              <button
                type="button"
                aria-expanded={open}
                aria-label={open ? "Riduci" : "Mostra"}
                onClick={() => setOpen(!open)}
                className="flex size-6 items-center justify-center rounded-md text-muted-foreground hover:bg-hover hover:text-ai phone:size-9"
              >
                <ChevronDown className={cn("size-4 transition-transform", open && "rotate-180")} />
              </button>
            </>
          )
        )
      }
    >
      <AnimatePresence initial={false}>
        {there && open && (
          <motion.div
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ type: "spring", duration: 0.4, bounce: 0 }}
            className="overflow-hidden"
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
          </motion.div>
        )}
      </AnimatePresence>
    </AiBox>
  );
}
