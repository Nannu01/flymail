/** Leaving a mailing list: what will happen, then how it is going (docs/UI_SPEC.md §5). */
import { useQueryClient } from "@tanstack/react-query";
import {
  CalendarClock,
  Check,
  CircleAlert,
  ExternalLink,
  Globe,
  type LucideIcon,
  MailCheck,
  MailMinus,
  MousePointerClick,
  Send,
  Undo2,
  Zap,
} from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { toast } from "sonner";

import { SenderAvatar } from "@/components/mail/sender-avatar";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { refreshDrafts } from "@/features/compose/data";
import type { Unsubscribed } from "@/lib/bindings";
import { useSettings } from "@/lib/settings";
import { api, openExternal } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { useMail, type Leaving } from "./store";
import { personOf } from "./types";

type Phase = "ask" | "working" | "failed" | "takenBack" | Unsubscribed["outcome"];
type Step = { icon: LucideIcon; title: string; text: string };

/** The addresses of the lists hold long codes: who they belong to is what matters. */
function short(address: string): string {
  const [name = "", site] = address.split("@");
  return site && name.length > 20 ? `${name.slice(0, 12)}…@${site}` : address;
}

/** What happens, for each way a list has to be left. */
function stepsOf({ list, account }: Leaving): Step[] {
  const quiet: Step = {
    icon: MailCheck,
    title: "Non ti scrive più",
    text: "I messaggi già ricevuti restano dove sono.",
  };
  const removed: Step = {
    icon: CalendarClock,
    title: "Il mittente toglie il tuo indirizzo",
    text: "Spesso subito, a volte servono alcuni giorni.",
  };
  switch (list.way) {
    case "oneClick":
      return [
        {
          icon: Zap,
          title: "Flymail invia la richiesta",
          text: `A ${list.to}, senza aprire pagine.`,
        },
        removed,
        quiet,
      ];
    case "mail":
      return [
        {
          icon: Send,
          title: "Parte un'email già scritta",
          text: `Da ${account} a ${short(list.to)}.`,
        },
        removed,
        quiet,
      ];
    default:
      return [
        { icon: Globe, title: "Si apre una pagina nel browser", text: `È di ${list.to}.` },
        {
          icon: MousePointerClick,
          title: "Confermi lì",
          text: "Di solito basta un pulsante. Non serve la tua password.",
        },
        quiet,
      ];
  }
}

const TITLES: Record<Exclude<Phase, "ask">, string> = {
  working: "Invio la richiesta…",
  done: "Richiesta accettata",
  sending: "Richiesta in partenza",
  page: "Continua nel browser",
  refused: "Richiesta non accettata",
  failed: "La richiesta non è partita",
  takenBack: "Richiesta annullata",
};

export function UnsubscribeDialog() {
  const asked = useMail((s) => s.unsubscribing);
  // What it says must not change while it fades away.
  const [shown, setShown] = useState(asked);
  if (asked && asked !== shown) setShown(asked);
  return (
    <Dialog
      open={asked !== null}
      onOpenChange={(open) => !open && useMail.setState({ unsubscribing: null })}
    >
      <DialogContent
        className="gap-0 overflow-hidden rounded-2xl p-0 sm:max-w-md phone:top-auto phone:bottom-0 phone:max-h-[92dvh] phone:max-w-none phone:translate-y-0 phone:overflow-y-auto phone:rounded-b-none phone:border-x-0 phone:border-b-0 phone:pb-[var(--inset-bottom)] phone:data-[state=closed]:slide-out-to-bottom phone:data-[state=open]:slide-in-from-bottom"
        showCloseButton={false}
      >
        {shown && <Process key={shown.key} what={shown} />}
      </DialogContent>
    </Dialog>
  );
}

function Process({ what }: { what: Leaving }) {
  const client = useQueryClient();
  const [phase, setPhase] = useState<Phase>("ask");
  const [draft, setDraft] = useState<number | null>(null);
  const [page, setPage] = useState<string | null>(null);
  const sender = personOf(what.message.from, true);
  const { list } = what;
  const steps = stepsOf(what);
  const close = () => useMail.setState({ unsubscribing: null });

  const go = async () => {
    setPhase("working");
    try {
      const r = await api.mail.unsubscribe(what.message.id);
      if (r.outcome === "sending") {
        setDraft(r.draft);
        void refreshDrafts(client);
      }
      if (r.outcome === "page") {
        setPage(r.url);
        openExternal(r.url);
      }
      if (r.outcome === "refused") setPage(r.page ?? null);
      setPhase(r.outcome);
    } catch {
      setPhase("failed");
    }
  };

  const takeBack = async () => {
    if (draft === null) return;
    try {
      if (!(await api.compose.cancelSend(draft))) {
        toast("La richiesta è già partita");
        setDraft(null);
        return;
      }
      await api.compose.discard(draft);
      void refreshDrafts(client);
      setPhase("takenBack");
    } catch {
      toast.error("Non è stato possibile annullare");
    }
  };

  const bad = phase === "refused" || phase === "failed";
  const good = phase === "done" || phase === "sending" || phase === "page";
  /** Steps already behind, and the one going on. */
  const waiting = phase === "working" || (phase === "sending" && draft !== null);
  const behind = good && !waiting ? 1 : 0;
  const current = waiting ? 0 : good ? 1 : -1;

  return (
    <div className="flex min-w-0 flex-col">
      <div
        className={cn(
          "relative isolate flex flex-col items-center gap-4 overflow-hidden px-6 pt-9 pb-5 text-center transition-colors duration-500",
          good ? "leave-done" : "leave",
        )}
      >
        <Farewell sender={sender} mood={bad ? "bad" : good ? "good" : "ask"} busy={waiting} />
        <div className="flex w-full min-w-0 flex-col gap-1">
          <DialogTitle className="font-display text-lg leading-6 font-semibold tracking-tight text-balance break-words">
            {phase === "ask" ? `Non vuoi più ricevere «${sender.name}»?` : TITLES[phase]}
          </DialogTitle>
          <DialogDescription aria-live="polite" className="text-sm text-balance break-words">
            {subtitle(
              phase,
              what,
              sender.name,
              phase === "sending" ? draft === null : page !== null,
            )}
          </DialogDescription>
        </div>
      </div>

      {!bad && phase !== "takenBack" && (
        <ol className="mx-5 mt-1 flex flex-col rounded-2xl border bg-island/60 px-4 pt-4 pb-3">
          {steps.map((s, i) => (
            <StepRow
              key={s.title}
              step={s}
              state={i < behind ? "done" : i === current ? "now" : "next"}
              busy={waiting}
              last={i === steps.length - 1}
            />
          ))}
        </ol>
      )}
      {good && (
        <p className="mx-5 mt-3 rounded-xl bg-hover px-3 py-2 text-xs text-muted-foreground">
          Se tra una decina di giorni ti scrive ancora, segnalalo come spam.
        </p>
      )}

      <div className="flex gap-2 px-6 pt-5 pb-6 phone:pb-4 [&>button]:min-w-0 [&>button]:flex-1">
        {(phase === "ask" || phase === "working") && (
          <>
            <Button variant="outline" className="rounded-xl" onClick={close}>
              {phase === "ask" ? "Continua a riceverle" : "Chiudi"}
            </Button>
            <Button
              variant="destructive"
              className="leave-button ai-shine rounded-xl transition-[scale] active:scale-[0.97]"
              data-busy={phase === "working"}
              disabled={phase === "working"}
              onClick={() => void go()}
            >
              {list.way === "page" ? <ExternalLink /> : <MailMinus />}
              {list.way === "page" ? "Apri la pagina" : "Disiscriviti"}
            </Button>
          </>
        )}
        {phase === "sending" && draft !== null && (
          <TakeBack onClick={() => void takeBack()} onLate={() => setDraft(null)} />
        )}
        {phase === "page" && page && (
          <Button variant="outline" onClick={() => openExternal(page)}>
            <ExternalLink /> Riapri la pagina
          </Button>
        )}
        {bad && (
          <Button variant="outline" onClick={close}>
            Chiudi
          </Button>
        )}
        {phase === "refused" && page && (
          <Button onClick={() => openExternal(page)}>
            <ExternalLink /> Apri la pagina
          </Button>
        )}
        {phase === "failed" && <Button onClick={() => void go()}>Riprova</Button>}
        {(good || phase === "takenBack") && <Button onClick={close}>Fatto</Button>}
      </div>
    </div>
  );
}

/** Who is about to stop writing: rings go out from them, then they fade and the mark is green. */
function Farewell({
  sender,
  mood,
  busy,
}: {
  sender: ReturnType<typeof personOf>;
  mood: "ask" | "good" | "bad";
  busy: boolean;
}) {
  const Icon = mood === "bad" ? CircleAlert : mood === "good" ? Check : MailMinus;
  return (
    <div className="relative">
      {mood !== "good" &&
        [0, 1, 2].map((i) => (
          <span
            key={i}
            aria-hidden
            className={cn("leave-ring", busy && "leave-ring-fast")}
            style={{ animationDelay: `${i * (busy ? 0.4 : 1.1)}s` }}
          />
        ))}
      <motion.div
        initial={{ scale: 0.7, opacity: 0 }}
        animate={{ scale: mood === "good" ? 0.92 : 1, opacity: 1 }}
        transition={{ type: "spring", stiffness: 300, damping: 20 }}
        className={cn(
          "relative rounded-full ring-4 ring-background transition-[filter,opacity] duration-500",
          mood === "good" && "opacity-55 grayscale",
        )}
      >
        <SenderAvatar person={sender} size={68} />
      </motion.div>
      <AnimatePresence mode="popLayout" initial={false}>
        <motion.span
          key={mood}
          initial={{ scale: 0.3, opacity: 0, rotate: -30 }}
          animate={{ scale: 1, opacity: 1, rotate: 0 }}
          exit={{ scale: 0.3, opacity: 0 }}
          transition={{ type: "spring", stiffness: 420, damping: 20 }}
          className={cn(
            "absolute -right-2 -bottom-1.5 flex size-8 items-center justify-center rounded-full border-3 border-background text-white",
            mood === "good" ? "bg-success" : "bg-destructive",
          )}
        >
          <Icon className="size-4" strokeWidth={mood === "good" ? 3 : 2.3} />
        </motion.span>
      </AnimatePresence>
    </div>
  );
}

/** `further`: there is a page to try, or the message has left. */
function subtitle(phase: Phase, { list }: Leaving, sender: string, further: boolean): string {
  switch (phase) {
    case "ask":
      return "Ecco che cosa succede.";
    case "working":
      return `Contatto ${list.to}.`;
    case "done":
      return `${list.to} ha ricevuto la richiesta per «${sender}».`;
    case "sending":
      return further
        ? `L'email per ${short(list.to)} è affidata al tuo account.`
        : `L'email per ${short(list.to)} parte tra pochi secondi.`;
    case "page":
      return `La disiscrizione si conferma sulla pagina di ${list.to}.`;
    case "refused":
      return further
        ? `${list.to} non l'ha presa. Puoi provare dalla sua pagina.`
        : `${list.to} non l'ha presa. Puoi segnalare il messaggio come spam.`;
    case "failed":
      return "Controlla la connessione e riprova tra poco.";
    case "takenBack":
      return "Non è partito niente: continuerai a ricevere questi messaggi.";
  }
}

/** The message waits the seconds chosen in Settings → Composizione: after them it is too late. */
function TakeBack({ onClick, onLate }: { onClick: () => void; onLate: () => void }) {
  const { undoSeconds: seconds } = useSettings().compose;
  const [left, setLeft] = useState(seconds);
  useEffect(() => {
    const end = Date.now() + seconds * 1000;
    const id = setInterval(() => {
      const now = Math.ceil((end - Date.now()) / 1000);
      setLeft(Math.max(0, now));
      if (now <= 0) onLate();
    }, 250);
    return () => clearInterval(id);
    // The countdown starts once.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [seconds]);
  if (left === 0) return null;
  return (
    <Button variant="outline" className="tabular" onClick={onClick}>
      <Undo2 /> Annulla ({left})
    </Button>
  );
}

function StepRow({
  step: { icon: Icon, title, text },
  state,
  busy,
  last,
}: {
  step: Step;
  state: "done" | "now" | "next";
  busy: boolean;
  last: boolean;
}) {
  return (
    <li className="flex min-w-0 gap-3.5">
      <div className="flex shrink-0 flex-col items-center">
        <span
          className={cn(
            "relative flex size-9 items-center justify-center rounded-full bg-hover text-muted-foreground transition-colors duration-300",
            state === "now" && "bg-destructive/12 text-destructive",
            state === "next" && !busy && "bg-destructive/8 text-destructive/80",
            state === "done" && "bg-success/15 text-success",
          )}
        >
          {state === "now" && busy && (
            <span className="absolute inset-0 animate-spin rounded-full border-2 border-destructive border-t-transparent motion-reduce:animate-none" />
          )}
          <AnimatePresence mode="popLayout" initial={false}>
            <motion.span
              key={state === "done" ? "done" : "icon"}
              initial={{ scale: 0.5, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
              exit={{ scale: 0.5, opacity: 0 }}
            >
              {state === "done" ? (
                <Check className="size-4.5" strokeWidth={2.6} />
              ) : (
                <Icon className="size-4.5" strokeWidth={1.9} />
              )}
            </motion.span>
          </AnimatePresence>
        </span>
        {!last && (
          <span className="relative my-1 w-0.5 flex-1 overflow-hidden rounded-full bg-border">
            <motion.span
              className="absolute inset-0 origin-top rounded-full bg-success"
              initial={false}
              animate={{ scaleY: state === "done" ? 1 : 0 }}
              transition={{ duration: 0.45, ease: "easeOut" }}
            />
          </span>
        )}
      </div>
      <div className={cn("min-w-0 flex-1 pt-1", last ? "pb-1" : "pb-4")}>
        <div className="text-sm leading-5 font-medium">{title}</div>
        <div className="text-xs leading-4.5 break-words text-muted-foreground">{text}</div>
      </div>
    </li>
  );
}
