/** The steps of the AI, one under the other as they happen: a line of light joins them. */
import {
  BrainCircuit,
  Check,
  ChevronDown,
  Clock,
  ListChecks,
  X,
  type LucideIcon,
} from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";

import { cn } from "@/lib/utils";

import { lookOf, type Doing } from "./doing";
import { AiIcon } from "./spark";

type Phase = Doing["state"];

/** While it works: what it has done, then what it is doing. */
export function Trail({ doing }: { doing: Doing[] }) {
  // Between two steps it thinks. Told late, or it would blink at each one.
  const still = doing.every((d) => d.state !== "running");
  const [thinking, setThinking] = useState(true);
  useEffect(() => {
    const id = setTimeout(() => setThinking(still), still ? 450 : 0);
    return () => clearTimeout(id);
  }, [still, doing.length]);
  return (
    <ol role="status" aria-label="Che cosa sto facendo" className="flex flex-col">
      <AnimatePresence initial={false}>
        {doing.map((d, i) => {
          const { icon, text, about } = lookOf(d);
          return (
            <Line
              key={d.id}
              icon={icon}
              text={text}
              about={about}
              phase={d.state}
              joined={i < doing.length - 1 || thinking}
            />
          );
        })}
        {thinking && still && (
          <Line
            key="thinking"
            icon={BrainCircuit}
            text={doing.length === 0 ? "Leggo la richiesta" : "Penso al passo successivo"}
            about=""
            phase="running"
            joined={false}
          />
        )}
      </AnimatePresence>
    </ol>
  );
}

/** When it has finished they fold into one line. */
export function PastTrail({ doing }: { doing: Doing[] }) {
  const [open, setOpen] = useState(false);
  if (doing.length === 0) return null;
  const failed = doing.some((d) => d.state === "failed");
  return (
    <div>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className="flex items-center gap-1.5 rounded-full border bg-island/70 py-1 pr-2.5 pl-1.5 text-xs text-muted-foreground transition-colors hover:bg-hover hover:text-foreground phone:py-1.5"
      >
        <motion.span
          initial={{ scale: 0.3 }}
          animate={{ scale: 1 }}
          transition={{ type: "spring", duration: 0.45, bounce: 0.5 }}
          className={cn(
            "flex size-4.5 items-center justify-center rounded-full text-white",
            failed ? "bg-warning" : "bg-success",
          )}
        >
          {failed ? (
            <ListChecks className="size-3" strokeWidth={2.6} />
          ) : (
            <Check className="size-3" strokeWidth={3.2} />
          )}
        </motion.span>
        {doing.length === 1 ? "1 passaggio" : `${doing.length} passaggi`}
        <ChevronDown className={cn("size-3 transition-transform", open && "rotate-180")} />
      </button>
      <AnimatePresence initial={false}>
        {open && (
          <motion.ol
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ duration: 0.2 }}
            className="flex flex-col overflow-hidden"
          >
            <li aria-hidden className="h-2" />
            {doing.map((d, i) => {
              const { icon, text, about } = lookOf(d);
              return (
                <Line
                  key={d.id}
                  icon={icon}
                  text={text}
                  about={about}
                  phase={d.state}
                  joined={i < doing.length - 1}
                />
              );
            })}
          </motion.ol>
        )}
      </AnimatePresence>
    </div>
  );
}

function Line({
  icon: Icon,
  text,
  about,
  phase,
  joined,
}: {
  icon: LucideIcon;
  text: string;
  about: string;
  phase: Phase;
  joined: boolean;
}) {
  const running = phase === "running";
  return (
    <motion.li
      initial={{ opacity: 0, x: -10 }}
      animate={{ opacity: 1, x: 0 }}
      exit={{ opacity: 0, transition: { duration: 0.1 } }}
      transition={{ type: "spring", duration: 0.45, bounce: 0.2 }}
      className="relative flex min-h-9 items-start gap-3 pb-2 text-sm"
    >
      {joined && (
        <motion.span
          aria-hidden
          initial={{ scaleY: 0 }}
          animate={{ scaleY: 1 }}
          transition={{ duration: 0.3, ease: "easeOut" }}
          className="ai-thread absolute top-7 -bottom-0.5 left-[13px] w-0.5 origin-top rounded-full"
        />
      )}
      <span
        className={cn(
          "relative flex size-7 shrink-0 items-center justify-center rounded-full",
          running ? "ai-orbit" : phase === "failed" ? "bg-destructive/12" : "ai-soft",
        )}
      >
        {running ? (
          <AiIcon icon={Icon} className="size-3.5" />
        ) : (
          <>
            <Icon
              className={cn("size-3.5", phase === "failed" ? "text-destructive" : "text-ai")}
              strokeWidth={2}
            />
            <motion.span
              aria-hidden
              initial={{ scale: 0 }}
              animate={{ scale: 1 }}
              transition={{ type: "spring", duration: 0.45, bounce: 0.55 }}
              className={cn(
                "absolute -right-1 -bottom-0.5 flex size-3.5 items-center justify-center rounded-full text-white ring-2 ring-island",
                phase === "failed"
                  ? "bg-destructive"
                  : phase === "ready"
                    ? "bg-warning"
                    : "bg-success",
              )}
            >
              {phase === "ready" ? (
                <Clock className="size-2.5" strokeWidth={3} />
              ) : phase === "failed" ? (
                <X className="size-2.5" strokeWidth={3.5} />
              ) : (
                <Check className="size-2.5" strokeWidth={3.5} />
              )}
            </motion.span>
          </>
        )}
      </span>
      <span className="min-w-0 flex-1 pt-1">
        <span className={cn(running ? "ai-text font-medium" : "text-muted-foreground")}>
          {text}
          {running && "…"}
        </span>
        {about && <span className="text-muted-foreground"> {about}</span>}
      </span>
    </motion.li>
  );
}

/** Everything has been done: the mark is drawn, and a wave leaves it. */
export function AllDone({ count }: { count: number }) {
  return (
    <motion.div
      role="status"
      initial={{ opacity: 0, y: 8, scale: 0.97 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      transition={{ type: "spring", duration: 0.5, bounce: 0.25 }}
      className="flex items-center gap-3 rounded-xl border border-success/35 bg-success/8 px-3 py-2.5 text-sm"
    >
      <span className="relative flex size-7 shrink-0 items-center justify-center rounded-full bg-success text-white">
        <motion.span
          aria-hidden
          className="absolute inset-0 rounded-full border-2 border-success"
          initial={{ scale: 1, opacity: 0.7 }}
          animate={{ scale: 2, opacity: 0 }}
          transition={{ duration: 0.8, ease: "easeOut", delay: 0.15 }}
        />
        <svg viewBox="0 0 24 24" className="size-4.5" fill="none" aria-hidden>
          <motion.path
            d="M5.5 12.5l4.3 4.3L18.5 8"
            stroke="currentColor"
            strokeWidth={3}
            strokeLinecap="round"
            strokeLinejoin="round"
            initial={{ pathLength: 0 }}
            animate={{ pathLength: 1 }}
            transition={{ duration: 0.35, ease: "easeOut", delay: 0.12 }}
          />
        </svg>
      </span>
      <span>
        <span className="font-semibold">Fatto tutto</span>
        <span className="text-muted-foreground">
          {" "}
          · {count === 1 ? "1 azione completata" : `${count} azioni completate`}
        </span>
      </span>
    </motion.div>
  );
}
