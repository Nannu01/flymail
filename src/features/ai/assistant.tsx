/**
 * The AI at work on what the user asks, in the window of the commander (docs/UI_SPEC.md §16.2):
 * it answers, or prepares changes that are shown one by one.
 */
import { useQueryClient } from "@tanstack/react-query";
import {
  ArrowUp,
  BookUser,
  CalendarDays,
  Check,
  ChevronDown,
  CircleStop,
  Copy,
  Loader2,
  Mail,
  RotateCcw,
  TriangleAlert,
  Undo2,
  X,
  type LucideIcon,
} from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { GrowingTextarea } from "@/components/ui/growing-textarea";
import { useMail } from "@/features/mail/store";
import { targetThreads } from "@/features/shell/app-actions";
import type { Autonomy, Step_Serialize as Step, Turn } from "@/lib/bindings";
import { isPhone } from "@/lib/platform";
import { useSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { AUTONOMY } from "./autonomy";
import { useAi } from "./data";
import { ICON_OF, lookOf, onDoing, paced, type Doing } from "./doing";
import { AiGate, Problem } from "./gate";
import { askedBefore, forget, remember } from "./ideas";
import { openRef, parseRef, pieces } from "./open";
import { AiButton, AiIcon } from "./spark";
import { AllDone, PastTrail, Trail } from "./trail";
import { useIdeas } from "./use-ideas";

const SECTION: Record<string, string> = {
  home: "Home",
  mail: "Posta",
  calendar: "Calendario",
  contacts: "Contatti",
};

const AREA: Record<Step["area"], LucideIcon> = {
  mail: Mail,
  calendar: CalendarDays,
  contacts: BookUser,
};

type Round = {
  asked: string;
  answered: string | null;
  steps: Step[];
  /** What it did to get there. */
  doing: Doing[];
  error?: unknown;
};

/** What the model hears of the rounds before. */
const told = (rounds: Round[]): Turn[] =>
  rounds
    .filter((r) => r.answered !== null)
    .map((r) => ({
      asked: r.asked,
      answered: [
        r.answered!,
        ...r.steps.map(
          (s) =>
            `(${s.state === "done" ? "fatto" : s.state === "failed" ? "non riuscito" : "non avviato"}: ${s.summary}${s.target ? `, ${s.target}` : ""})`,
        ),
      ].join("\n"),
    }));

export function Assistant({
  initial,
  onBack,
  onClose,
}: {
  initial: string;
  onBack: () => void;
  onClose: () => void;
}) {
  const ai = useAi();
  const client = useQueryClient();
  const settings = useSettings();
  const section = useMail((s) => s.section);
  const [autonomy, setAutonomy] = useState<Autonomy>(settings.ai.autonomy);
  const [threads, setThreads] = useState(() => (section === "mail" ? targetThreads() : []));
  const [text, setText] = useState(initial);
  const [rounds, setRounds] = useState<Round[]>([]);
  const [asked, setAsked] = useState(askedBefore);
  const [busy, setBusy] = useState<"asking" | "starting" | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLTextAreaElement>(null);
  const alive = useRef(true);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      void api.ai.stop();
    };
  }, []);

  const pace = useRef<ReturnType<typeof paced> | null>(null);
  useEffect(() => {
    const show = (d: Doing) =>
      setRounds((all) => {
        const now = all.at(-1);
        if (!now) return all;
        const known = now.doing.some((o) => o.id === d.id);
        const next: Round = {
          ...now,
          doing: known ? now.doing.map((o) => (o.id === d.id ? d : o)) : [...now.doing, d],
          // Those the user has started turn green one by one.
          steps:
            d.step !== null && d.state === "done"
              ? now.steps.map((s) => (s.id === d.step ? { ...s, state: "done" } : s))
              : now.steps,
        };
        return [...all.slice(0, -1), next];
      });
    return onDoing((d) => {
      if (d.step === null) return show(d);
      const still = document.documentElement.dataset.reduceMotion === "true";
      pace.current ??= paced(show, still ? 0 : 420);
      pace.current.push(d);
    });
  }, []);

  const last = rounds.length;
  const moves = rounds.at(-1)?.doing.length ?? 0;
  useEffect(() => {
    list.current?.scrollTo?.({ top: list.current.scrollHeight, behavior: "smooth" });
  }, [last, moves, busy]);

  const refresh = () => {
    for (const key of ["mail", "calendar", "contacts", "compose", "agents"])
      void client.invalidateQueries({ queryKey: [key] });
  };
  const change = (patch: Partial<Round>) =>
    setRounds((all) => all.map((r, i) => (i === all.length - 1 ? { ...r, ...patch } : r)));

  const ask = async (asked: string, before = rounds) => {
    if (!asked.trim() || busy) return;
    setText("");
    remember(asked);
    setRounds([...before, { asked: asked.trim(), answered: null, steps: [], doing: [] }]);
    setBusy("asking");
    try {
      const report = await api.ai.command({
        text: asked.trim(),
        autonomy,
        before: told(before),
        section: SECTION[section] ?? section,
        threads,
      });
      if (!alive.current) return;
      change({ answered: report.text, steps: report.steps });
      if (report.steps.some((s) => s.state === "done")) refresh();
    } catch (error) {
      if (alive.current) change({ error });
    }
    setBusy(null);
  };
  const start = async (steps: number[]) => {
    setBusy("starting");
    try {
      const done = await api.ai.start(steps);
      await pace.current?.shown();
      if (!alive.current) return;
      change({ steps: done });
      refresh();
      if (done.some((s) => s.state === "failed")) toast.error("Una delle azioni non è riuscita");
    } catch {
      toast.error("Non è riuscito. Riprova.");
    }
    setBusy(null);
  };
  const stop = () => {
    void api.ai.stop();
    // The question comes back, to be written better.
    setRounds((all) => all.slice(0, -1));
    setText(rounds.at(-1)?.asked ?? "");
    setBusy(null);
  };

  const level = AUTONOMY.find((a) => a.id === autonomy)!;
  const ideas = useIdeas(section, threads, asked);

  return (
    <div className="flex max-h-[min(640px,74vh)] min-h-0 flex-col phone:max-h-[82vh]">
      <div className="flex items-start gap-3 px-4 pt-3.5 pb-2.5">
        <button
          type="button"
          aria-label="Torna ai comandi"
          title="Torna ai comandi"
          onClick={onBack}
          className="ai-fill ai-shine mt-0.5 flex size-8 shrink-0 items-center justify-center rounded-xl"
          data-busy={busy !== null}
        >
          <AiSpark busy={busy !== null} />
        </button>
        <GrowingTextarea
          ref={box}
          autoFocus
          rows={1}
          value={text}
          aria-label="Che cosa vuoi chiedere all'AI"
          placeholder={
            rounds.length > 0
              ? "Continua, o chiedi altro…"
              : isPhone
                ? "Chiedi all'AI…"
                : "Chiedi, o fai fare qualcosa…"
          }
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Backspace" && text === "" && rounds.length === 0 && !busy) {
              e.preventDefault();
              onBack();
            }
            if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
            e.preventDefault();
            void ask(text);
          }}
          className="max-h-[min(22rem,40vh)] min-h-9 min-w-0 flex-1 resize-none bg-transparent py-1.5 text-base outline-none placeholder:text-muted-foreground"
        />
        {busy === "asking" ? (
          <Button
            variant="outline"
            size="icon-sm"
            className="rounded-full"
            aria-label="Interrompi"
            title="Interrompi"
            onClick={stop}
          >
            <CircleStop />
          </Button>
        ) : (
          <AiButton
            size="icon-sm"
            aria-label="Chiedi"
            disabled={!text.trim() || !ai.ready || busy !== null}
            onClick={() => void ask(text)}
          >
            <ArrowUp />
          </AiButton>
        )}
      </div>

      <div ref={list} className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-4">
        {!ai.ready ? (
          <div className="pb-4">
            <AiGate ai={ai}>{null}</AiGate>
          </div>
        ) : rounds.length === 0 ? (
          // Only to begin with: whoever writes wants to read what they write.
          <AnimatePresence>
            {text === "" && (
              <motion.ul
                aria-label="Proposte"
                initial={{ height: 0, opacity: 0 }}
                animate={{ height: "auto", opacity: 1 }}
                exit={{ height: 0, opacity: 0 }}
                transition={{ duration: 0.18, ease: "easeOut" }}
                className="flex flex-col gap-0.5 overflow-hidden"
              >
                {ideas.map(({ icon, text: idea, again }, i) => (
                  <motion.li
                    key={idea}
                    className="group/idea relative"
                    initial={{ opacity: 0, x: -10 }}
                    animate={{ opacity: 1, x: 0 }}
                    transition={{ delay: 0.03 + i * 0.04 }}
                  >
                    <button
                      type="button"
                      onClick={() => {
                        // Written, not sent: a detail is often to be changed.
                        setText(idea);
                        requestAnimationFrame(() => {
                          box.current?.focus();
                          box.current?.setSelectionRange(idea.length, idea.length);
                        });
                      }}
                      className="flex w-full items-center gap-3 rounded-lg px-2 py-2 text-left text-sm hover:bg-ai/8"
                    >
                      <AiIcon icon={icon} />
                      <span className={cn("min-w-0", again && "pr-7")}>{idea}</span>
                    </button>
                    {again && (
                      <button
                        type="button"
                        aria-label={`Non proporre più «${idea}»`}
                        title="Non proporla più"
                        onClick={() => {
                          forget(idea);
                          setAsked(askedBefore());
                        }}
                        className="absolute top-1/2 right-1.5 -translate-y-1/2 rounded-md p-1 text-muted-foreground opacity-0 group-hover/idea:opacity-100 hover:bg-hover hover:text-foreground focus-visible:opacity-100 phone:opacity-60"
                      >
                        <X className="size-3.5" />
                      </button>
                    )}
                  </motion.li>
                ))}
                <li aria-hidden className="h-2.5 shrink-0" />
              </motion.ul>
            )}
          </AnimatePresence>
        ) : (
          <div className="flex flex-col gap-4 pb-4">
            {rounds.map((r, i) => (
              <div key={i} className="flex flex-col gap-3">
                <p className="ai-soft self-end rounded-2xl rounded-br-md px-3.5 py-2 text-sm break-words select-text">
                  {r.asked}
                </p>
                {r.error !== undefined ? (
                  <Problem
                    error={r.error}
                    ai={ai}
                    onRetry={() => void ask(r.asked, rounds.slice(0, i))}
                  />
                ) : r.answered === null ? (
                  <Trail doing={r.doing} />
                ) : (
                  <Answer
                    round={r}
                    // What an older round prepared is gone.
                    current={i === rounds.length - 1}
                    busy={busy !== null}
                    onStart={(ids) => void start(ids)}
                    onLeave={() => change({ steps: r.steps.filter((s) => s.state !== "waiting") })}
                    onOpen={onClose}
                  />
                )}
              </div>
            ))}
          </div>
        )}
      </div>

      <footer className="flex items-center gap-1.5 border-t border-ai/20 px-3 py-2">
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <button
              type="button"
              aria-label={`Autonomia: ${level.label}`}
              title={level.hint}
              className="ai-soft flex h-7 shrink-0 whitespace-nowrap items-center gap-1.5 rounded-full px-2.5 text-xs font-medium text-ai outline-none hover:brightness-105 focus-visible:ring-2 focus-visible:ring-ai/40 phone:h-9"
            >
              <AiIcon icon={level.icon} className="size-3.5" />
              {level.label}
              <ChevronDown className="size-3 opacity-70" />
            </button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" side="top" className="w-76 rounded-xl p-1.5">
            {AUTONOMY.map((a) => (
              <DropdownMenuItem
                key={a.id}
                onSelect={() => setAutonomy(a.id)}
                className={cn(
                  "items-start gap-2.5 rounded-lg p-2.5",
                  a.id === autonomy && "ai-soft",
                )}
              >
                <AiIcon icon={a.icon} className="mt-0.5 size-4.5" />
                <span className="min-w-0 flex-1">
                  <span className="block font-medium">{a.label}</span>
                  <span className="block text-xs text-muted-foreground">{a.hint}</span>
                </span>
                {a.id === autonomy && <Check className="mt-0.5 size-4 text-ai" />}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
        {threads.length > 0 && (
          <span className="flex h-7 min-w-0 items-center gap-1 rounded-full border px-2.5 text-xs text-muted-foreground phone:h-9">
            <Mail className="size-3 shrink-0" />
            <span className="truncate">
              {threads.length === 1 ? "La conversazione aperta" : `${threads.length} conversazioni`}
            </span>
            <button
              type="button"
              aria-label="Non parlare di queste"
              title="Non parlare di queste"
              className="-mr-1 rounded-full p-0.5 hover:bg-hover hover:text-foreground"
              onClick={() => setThreads([])}
            >
              <X className="size-3" />
            </button>
          </span>
        )}
        {rounds.length > 0 && !busy && (
          <Button
            variant="ghost"
            size="xs"
            className="ml-auto text-muted-foreground"
            onClick={() => {
              setRounds([]);
              box.current?.focus();
            }}
          >
            <RotateCcw /> Ricomincia
          </Button>
        )}
      </footer>
    </div>
  );
}

function AiSpark({ busy }: { busy: boolean }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="currentColor"
      className={cn("size-4.5 text-white", busy && "ai-breathe")}
      aria-hidden
    >
      <path d="M11 3.2c.3-1 1.7-1 2 0l1.5 4.9a2 2 0 0 0 1.4 1.4l4.9 1.5c1 .3 1 1.7 0 2l-4.9 1.5a2 2 0 0 0-1.4 1.4L13 20.8c-.3 1-1.7 1-2 0l-1.5-4.9a2 2 0 0 0-1.4-1.4L3.2 13c-1-.3-1-1.7 0-2l4.9-1.5a2 2 0 0 0 1.4-1.4z" />
    </svg>
  );
}

function Answer({
  round,
  current,
  busy,
  onStart,
  onLeave,
  onOpen,
}: {
  round: Round;
  current: boolean;
  busy: boolean;
  onStart: (steps: number[]) => void;
  onLeave: () => void;
  onOpen: () => void;
}) {
  const [without, setWithout] = useState<ReadonlySet<number>>(new Set());
  const waiting = round.steps.filter((s) => s.state !== "done");
  const chosen = waiting.filter((s) => !without.has(s.id));
  /** What is being done now, of what the user has started. */
  const now = round.doing.findLast((d) => d.step !== null && d.state === "running");
  const open = (ref: string) => {
    const target = parseRef(ref);
    if (!target) return;
    onOpen();
    void openRef(target);
  };
  return (
    <motion.div
      initial={{ opacity: 0, y: 8 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ type: "spring", duration: 0.45, bounce: 0.15 }}
      className="flex min-w-0 flex-col gap-3"
    >
      <PastTrail doing={round.doing.filter((d) => d.step === null)} />
      <div className="flex flex-col gap-1 text-sm leading-relaxed break-words select-text">
        {round.answered!.split("\n").map((line, i) => {
          const point = /^\s*[-•*]\s+/.exec(line);
          const words = point ? line.slice(point[0].length) : line;
          if (!words.trim()) return null;
          return (
            <p key={i} className={cn(point && "flex gap-2.5")}>
              {point && (
                <span
                  aria-hidden
                  className="mt-[0.6em] size-1.5 shrink-0 rounded-full"
                  style={{ background: "var(--ai-lines)" }}
                />
              )}
              <span className="min-w-0">
                {pieces(words).map((p, j) =>
                  p.ref ? (
                    <button
                      key={j}
                      type="button"
                      onClick={() => {
                        onOpen();
                        void openRef(p.ref!);
                      }}
                      className="rounded font-medium text-ai underline decoration-ai/40 underline-offset-2 hover:decoration-ai"
                    >
                      {p.text}
                    </button>
                  ) : (
                    p.text
                  ),
                )}
              </span>
            </p>
          );
        })}
      </div>
      {round.steps.length > 0 && (
        <ul className="flex flex-col gap-1.5">
          {round.steps.map((s, i) => (
            <motion.li
              key={s.id}
              layout="position"
              initial={{ opacity: 0, y: 8 }}
              animate={{ opacity: 1, y: 0 }}
              transition={{ delay: i * 0.05 }}
            >
              <StepRow
                step={s}
                usable={current && !busy}
                running={current && busy && now?.step === s.id}
                left={without.has(s.id)}
                onToggle={() =>
                  setWithout((w) => {
                    const next = new Set(w);
                    if (!next.delete(s.id)) next.add(s.id);
                    return next;
                  })
                }
                onOpen={open}
              />
            </motion.li>
          ))}
        </ul>
      )}
      {!busy && round.steps.length > 0 && waiting.length === 0 && (
        <AllDone count={round.steps.length} />
      )}
      {current && waiting.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5">
          <AiButton
            size="sm"
            busy={busy}
            disabled={busy || chosen.length === 0}
            onClick={() => onStart(chosen.map((s) => s.id))}
          >
            {busy ? <Loader2 className="animate-spin" /> : <Check />}
            {busy
              ? now
                ? `${lookOf(now).text}…`
                : "Eseguo…"
              : waiting.some((s) => s.state === "failed")
                ? "Riprova"
                : chosen.length === 1
                  ? "Esegui"
                  : `Esegui ${chosen.length} azioni`}
          </AiButton>
          {!busy && (
            <Button size="sm" variant="ghost" onClick={onLeave}>
              Lascia stare
            </Button>
          )}
        </div>
      )}
    </motion.div>
  );
}

/** The link of a call does not exist until its event does. */
const readable = (text: string) =>
  text.replace(/https:\/\/meet\.google\.com\/evento-\d+/g, "[link di Google Meet]");

function StepRow({
  step: s,
  usable,
  running,
  left,
  onToggle,
  onOpen,
}: {
  step: Step;
  usable: boolean;
  running: boolean;
  /** The user took it away. */
  left: boolean;
  onToggle: () => void;
  onOpen: (ref: string) => void;
}) {
  // What cannot be taken back is read before it leaves, not after.
  const [open, setOpen] = useState(s.delicate && s.state === "waiting");
  const [undone, setUndone] = useState(false);
  const Icon = s.tool ? ICON_OF(s.tool) : AREA[s.area];
  const { facts, text, items } = s.details;
  const more = facts.length > 0 || text !== null || items.length > 0;
  const undo = () =>
    void api.agents
      .undo(s.undo!)
      .then((ok) => (ok ? setUndone(true) : toast.error("Non si può più annullare")))
      .catch(() => toast.error("Non è riuscito. Riprova."));
  return (
    <div
      className={cn(
        "overflow-hidden rounded-xl border bg-island/80 text-sm transition-opacity",
        left && "opacity-50",
        s.state === "failed" && "border-destructive/50",
      )}
    >
      <div className="flex items-center gap-2.5 py-2 pr-2 pl-2.5">
        {s.state === "done" ? (
          <motion.span
            initial={{ scale: 0.4 }}
            animate={{ scale: 1 }}
            transition={{ type: "spring", duration: 0.4, bounce: 0.5 }}
            className="flex size-6 shrink-0 items-center justify-center rounded-full bg-success text-white"
          >
            <Check className="size-3.5" strokeWidth={3} />
          </motion.span>
        ) : s.state === "failed" ? (
          <TriangleAlert className="size-5 shrink-0 text-destructive" />
        ) : (
          <span className="flex size-6 shrink-0 items-center justify-center">
            <span
              className={cn(
                "flex size-6 items-center justify-center rounded-full",
                running && "ai-orbit",
              )}
            >
              <AiIcon icon={Icon} className={running ? "size-3.5" : "size-4.5"} />
            </span>
          </span>
        )}
        <button
          type="button"
          disabled={!more}
          aria-expanded={more ? open : undefined}
          onClick={() => setOpen(!open)}
          className="flex min-w-0 flex-1 items-center gap-1.5 text-left"
        >
          <span className={cn("min-w-0 flex-1 break-words", (left || undone) && "line-through")}>
            {s.summary}
          </span>
          {more && (
            <ChevronDown
              className={cn(
                "size-3.5 shrink-0 text-muted-foreground transition-transform",
                open && "rotate-180",
              )}
            />
          )}
        </button>
        {s.link && (
          <Tool
            label="Copia il link della videochiamata"
            icon={Copy}
            onClick={() =>
              void navigator.clipboard.writeText(s.link!).then(() => toast("Link copiato"))
            }
          />
        )}
        {s.state === "done" && s.undo !== null && !undone && (
          <Tool label="Annulla" icon={Undo2} onClick={undo} />
        )}
        {s.state === "done" && s.target && parseRef(s.target) && (
          <Button size="xs" variant="ghost" onClick={() => onOpen(s.target!)}>
            Apri
          </Button>
        )}
        {s.state !== "done" && usable && (
          <Tool label={left ? "Rimetti" : "Togli"} icon={left ? RotateCcw : X} onClick={onToggle} />
        )}
      </div>
      {s.error && <p className="px-3 pb-2 text-xs text-destructive">{s.error}</p>}
      <AnimatePresence initial={false}>
        {open && (
          <motion.div
            initial={{ height: 0 }}
            animate={{ height: "auto" }}
            exit={{ height: 0 }}
            transition={{ duration: 0.18 }}
            className="overflow-hidden"
          >
            <div className="flex flex-col gap-2 border-t px-3 py-2.5 text-xs select-text">
              {facts.length > 0 && (
                <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1">
                  {facts.map((f) => (
                    <div key={f.label} className="contents">
                      <dt className="text-muted-foreground">{f.label}</dt>
                      <dd className="break-words">{f.value}</dd>
                    </div>
                  ))}
                </dl>
              )}
              {text && (
                <p className="max-h-52 overflow-y-auto rounded-lg bg-hover/70 px-2.5 py-2 leading-relaxed break-words whitespace-pre-line">
                  {readable(text)}
                </p>
              )}
              {items.length > 0 && (
                <ul className="flex max-h-44 flex-col gap-0.5 overflow-y-auto">
                  {items.map((item, i) => (
                    <li key={i} className="truncate text-muted-foreground" title={item}>
                      {item}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

function Tool({
  label,
  icon: Icon,
  onClick,
}: {
  label: string;
  icon: LucideIcon;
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

/** On a phone it is one touch away, over the button to write. */
export function AssistantButton() {
  const ai = useAi();
  const checking = useMail((s) => s.checked.size > 0);
  const setCommander = useMail((s) => s.setCommander);
  if (!isPhone || !ai.shown || checking) return null;
  return (
    <motion.button
      type="button"
      aria-label="Chiedi all'AI"
      initial={{ scale: 0 }}
      animate={{ scale: 1 }}
      whileTap={{ scale: 0.9 }}
      transition={{ type: "spring", duration: 0.5, bounce: 0.35 }}
      onClick={() => setCommander(true, "", true)}
      className="ai-fill ai-shine absolute right-6 bottom-22 z-10 flex size-10 items-center justify-center rounded-xl shadow-[0_8px_22px_-8px_var(--ai-a)]"
    >
      <AiSpark busy={false} />
    </motion.button>
  );
}
