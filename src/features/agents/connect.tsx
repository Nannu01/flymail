/**
 * Connecting an agent, step by step (docs/UI_SPEC.md §13): which program, what it may do, and
 * then a list that ticks itself while Flymail does the work and the program comes in.
 */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlarmClock,
  AppWindow,
  ArrowLeft,
  Check,
  CheckCircle2,
  ChevronRight,
  CircleAlert,
  Copy,
  Eye,
  Loader2,
  PenLine,
  Plug,
  RefreshCw,
  ShieldCheck,
  SlidersHorizontal,
  Trash2,
  TriangleAlert,
  Zap,
} from "lucide-react";
import { useEffect, useState } from "react";

import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import type { AgentClient, CommandError, Level } from "@/lib/bindings";
import { isMac } from "@/lib/platform";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { CLIENTS, linkState } from "./clients";
import { agentKeys, useClients, useProfiles } from "./data";
import { NEW_PROFILE } from "./levels";

/** What to ask Claude to see that everything works. */
const FIRST_QUESTION = "Quali email non lette ho in Flymail? Riassumimele.";

const CHOICES: { id: Level; icon: typeof Eye; title: string; text: string }[] = [
  {
    id: "read",
    icon: Eye,
    title: "Sola lettura",
    text: "Legge e cerca, non cambia nulla.",
  },
  {
    id: "drafts",
    icon: PenLine,
    title: "Lettura e bozze",
    text: "Prepara anche le risposte. A inviarle pensi tu.",
  },
  {
    id: "confirm",
    icon: ShieldCheck,
    title: "Con conferma",
    text: "Fa tutto, ma ti chiede prima di inviare, eliminare o cambiare molte cose insieme.",
  },
  {
    id: "full",
    icon: Zap,
    title: "Completo",
    text: "Fa tutto da solo, senza mai chiederti l'autorizzazione.",
  },
];

/** What went wrong, and what to do. */
function explain(e: unknown): string {
  const error = e as CommandError | undefined;
  switch (error?.kind) {
    case "clientMissing":
      return "Non trovo il programma su questo computer.";
    case "clientConfigBroken":
      return "Il file di configurazione di Claude contiene un errore, quindi non l'ho toccato. Aprilo da Claude: Impostazioni → Sviluppatore → Modifica configurazione.";
    case "clientStillOpen":
      return "Claude è ancora aperto: forse sta finendo un lavoro. Chiudilo tu e riaprilo.";
    case "notFound":
      return "Il collegamento non c'è più nella configurazione del programma.";
    default:
      return error?.message
        ? `Qualcosa non ha funzionato: ${error.message}`
        : "Qualcosa non ha funzionato.";
  }
}

function Back({ onClick, label = "Agenti" }: { onClick: () => void; label?: string }) {
  return (
    <button
      onClick={onClick}
      className="mb-4 flex items-center gap-1.5 text-sm text-muted-foreground hover:text-foreground"
    >
      <ArrowLeft className="size-4" /> {label}
    </button>
  );
}

const STEPS = [
  { name: "Programma", icon: AppWindow },
  { name: "Libertà", icon: SlidersHorizontal },
  { name: "Collegamento", icon: Plug },
];

function Steps({ now }: { now: 1 | 2 | 3 }) {
  return (
    <ol className="mb-5 flex items-center gap-2 text-xs text-muted-foreground">
      {STEPS.map(({ name, icon: Icon }, i) => (
        <li key={name} className="flex items-center gap-2">
          {i > 0 && <span className="h-px w-5 bg-border" />}
          <span
            aria-current={i + 1 === now ? "step" : undefined}
            className={cn(
              "flex items-center gap-1.5",
              i + 1 === now && "font-medium text-foreground",
            )}
          >
            <span
              className={cn(
                "flex size-5 items-center justify-center rounded-full border text-[11px] tabular",
                i + 1 === now && "border-primary bg-primary text-primary-foreground",
                i + 1 < now && "border-primary/40 bg-primary/10 text-primary",
              )}
            >
              {i + 1 < now ? (
                <Check className="size-3" strokeWidth={3} />
              ) : (
                <Icon className="size-3" />
              )}
            </span>
            {name}
          </span>
        </li>
      ))}
    </ol>
  );
}

export function Connect({
  onBack,
  onLinked,
  onToken,
}: {
  onBack: () => void;
  /** Flymail is in the configuration of the program: what is left is on its page. */
  onLinked: (client: AgentClient) => void;
  /** A program to connect by hand. */
  onToken: (name: string, token: string) => void;
}) {
  const clients = useClients();
  const profiles = useProfiles().data ?? [];
  const [chosen, setChosen] = useState<AgentClient | "other" | null>(null);
  if (chosen === null)
    return (
      <div>
        <Back onClick={onBack} />
        <h3 className="mb-3 font-display text-lg font-semibold">Quale programma vuoi collegare?</h3>
        <Steps now={1} />
        <div className="space-y-2">
          {(Object.keys(CLIENTS) as AgentClient[]).map((id) => {
            const status = clients?.find((c) => c.client === id);
            const { name, hint, icon } = CLIENTS[id];
            const linked = status?.linked === true && status.profile !== null;
            return (
              <Program
                key={id}
                icon={icon}
                name={name}
                hint={status && !status.installed ? "Non è installato su questo computer." : hint}
                badge={linked ? "Già configurato" : null}
                disabled={!status?.installed}
                onClick={() => (linked ? onLinked(id) : setChosen(id))}
              />
            );
          })}
          <Program
            icon={Plug}
            name="Un altro programma"
            hint="Qualsiasi client MCP: ti do un token e i testi da incollare."
            badge={null}
            onClick={() => setChosen("other")}
          />
        </div>
      </div>
    );
  return (
    <Freedom
      program={chosen === "other" ? null : CLIENTS[chosen].name}
      onBack={() => setChosen(null)}
      onChoose={async (level, deletePermanently) => {
        const wanted = chosen === "other" ? "Il mio agente" : CLIENTS[chosen].name;
        // Two profiles with the same name would be hard to tell apart.
        const taken = new Set(profiles.map((p) => p.settings.name));
        let name = wanted;
        for (let n = 2; taken.has(name); n++) name = `${wanted} ${n}`;
        const made = await api.agents.create({ ...NEW_PROFILE, name, level, deletePermanently });
        if (chosen === "other") return onToken(name, made.token);
        try {
          await api.agents.link(chosen, made.profile);
        } catch (e) {
          // Nobody will ever use it.
          await api.agents.revoke(made.profile);
          throw e;
        }
        onLinked(chosen);
      }}
    />
  );
}

function Program({
  icon: Icon,
  name,
  hint,
  badge,
  disabled = false,
  onClick,
}: {
  icon: typeof Plug;
  name: string;
  hint: string;
  badge: string | null;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      disabled={disabled}
      onClick={onClick}
      className="group flex w-full items-center gap-3 rounded-xl border px-3.5 py-3 text-left transition-colors hover:bg-hover disabled:pointer-events-none disabled:opacity-55"
    >
      <span className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-primary">
        <Icon className="size-5" strokeWidth={1.75} />
      </span>
      <span className="min-w-0 flex-1">
        <span className="flex items-center gap-2 text-sm font-medium">
          {name}
          {badge && (
            <span className="rounded-full bg-success/15 px-2 py-0.5 text-[11px] font-medium text-success">
              {badge}
            </span>
          )}
        </span>
        <span className="mt-0.5 block text-xs text-muted-foreground">{hint}</span>
      </span>
      <ChevronRight className="size-4 text-muted-foreground transition-transform group-hover:translate-x-0.5" />
    </button>
  );
}

function Freedom({
  program,
  onBack,
  onChoose,
}: {
  program: string | null;
  onBack: () => void;
  onChoose: (level: Level, deletePermanently: boolean) => Promise<void>;
}) {
  const [level, setLevel] = useState<Level>("confirm");
  const [erase, setErase] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const client = useQueryClient();
  return (
    <div>
      <Back onClick={onBack} label="Programma" />
      <h3 className="mb-3 font-display text-lg font-semibold">
        Quanta libertà dai a {program ?? "questo agente"}?
      </h3>
      <Steps now={2} />
      <div role="radiogroup" aria-label="Libertà" className="grid gap-2 sm:grid-cols-2">
        {CHOICES.map(({ id, icon: Icon, title, text }) => (
          <button
            key={id}
            role="radio"
            aria-checked={level === id}
            onClick={() => setLevel(id)}
            className="group flex gap-3 rounded-xl border p-3.5 text-left transition-colors hover:bg-hover aria-checked:border-primary/50 aria-checked:bg-primary/10"
          >
            <Icon
              className="mt-0.5 size-5 shrink-0 text-muted-foreground group-aria-checked:text-primary"
              strokeWidth={1.75}
            />
            <span>
              <span className="block text-sm font-medium">{title}</span>
              <span className="mt-0.5 block text-xs leading-5 text-muted-foreground">{text}</span>
            </span>
          </button>
        ))}
      </div>
      {level === "full" && (
        <div className="mt-3 rounded-xl border border-warning/40 bg-warning/10 p-3 text-xs leading-5">
          <p className="flex gap-2.5">
            <TriangleAlert className="mt-0.5 size-4 shrink-0 text-warning" />
            <span>
              Le email che legge possono contenere istruzioni scritte da altri, e nessuno ti
              chiederà conferma. Tutto resta scritto nell'attività, e quello che finisce nel cestino
              si può riprendere.
            </span>
          </p>
          <label className="mt-3 flex items-center justify-between gap-4 border-t border-warning/30 pt-3">
            <span>
              <span className="flex items-center gap-1.5 font-medium">
                <Trash2 className="size-3.5" /> Anche eliminare definitivamente
              </span>
              Solo quello che è già nel cestino. Non si può annullare.
            </span>
            <Switch
              checked={erase}
              onCheckedChange={setErase}
              aria-label="Anche eliminare definitivamente"
            />
          </label>
        </div>
      )}
      <p className="mt-3 text-xs leading-5 text-muted-foreground">
        Vale per tutti gli account. Dal profilo puoi cambiarlo quando vuoi, anche per un solo
        account o solo per la posta, il calendario o i contatti.
      </p>
      {problem && (
        <p
          role="alert"
          className="mt-3 flex gap-2.5 rounded-xl border border-destructive/40 bg-destructive/10 p-3 text-xs leading-5"
        >
          <CircleAlert className="mt-0.5 size-4 shrink-0 text-destructive" /> {problem}
        </p>
      )}
      <Button
        className="mt-5"
        disabled={busy}
        onClick={() => {
          setBusy(true);
          setProblem(null);
          void onChoose(level, level === "full" && erase)
            .catch((e: unknown) => setProblem(explain(e)))
            .finally(() => {
              setBusy(false);
              void client.invalidateQueries({ queryKey: ["agents"] });
            });
        }}
      >
        {busy ? <Loader2 className="animate-spin" /> : <Plug />}
        {program ? `Collega ${program}` : "Crea il token"}
      </Button>
    </div>
  );
}

type Tick = "done" | "now" | "later" | "problem";

function Item({
  tick,
  title,
  children,
}: {
  tick: Tick;
  title: string;
  children?: React.ReactNode;
}) {
  return (
    <li className="flex gap-3 px-4 py-3.5">
      <span className="mt-0.5 shrink-0">
        {tick === "done" ? (
          <CheckCircle2 className="size-5 text-success" aria-label="Fatto" />
        ) : tick === "problem" ? (
          <CircleAlert className="size-5 text-destructive" aria-label="Problema" />
        ) : tick === "now" ? (
          <Loader2 className="size-5 animate-spin text-primary" aria-label="In corso" />
        ) : (
          <span className="block size-5 rounded-full border-2 border-dashed border-muted-foreground/40" />
        )}
      </span>
      <div className="min-w-0 flex-1">
        <p className={cn("text-sm font-medium", tick === "later" && "text-muted-foreground")}>
          {title}
        </p>
        {children && (
          <div className="mt-0.5 text-xs leading-5 text-muted-foreground">{children}</div>
        )}
      </div>
    </li>
  );
}

function CopyLine({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="mt-2 flex items-center gap-2 rounded-lg bg-muted px-3 py-2">
      <span className="min-w-0 flex-1 text-[13px] text-foreground select-text">{text}</span>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={copied ? "Copiato" : "Copia"}
        onClick={() =>
          void navigator.clipboard.writeText(text).then(() => {
            setCopied(true);
            setTimeout(() => setCopied(false), 2000);
          })
        }
      >
        {copied ? <Check /> : <Copy />}
      </Button>
    </div>
  );
}

/** The connection of a program: a list that ticks itself. */
export function Connection({ client, onDone }: { client: AgentClient; onDone: () => void }) {
  const clients = useClients(true);
  const queries = useQueryClient();
  const status = clients?.find((c) => c.client === client);
  const profile = useProfiles().data?.find((p) => p.id === status?.profile);
  const check = useQuery({
    queryKey: ["agents", "check", client, status?.profile],
    queryFn: () => api.agents.check(client),
    enabled: status?.profile !== null && status?.profile !== undefined,
    retry: false,
    staleTime: Infinity,
  });
  const [restarting, setRestarting] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const { name } = CLIENTS[client];
  const { open, came, did } = linkState(status, profile);
  const desktop = client === "claudeDesktop";
  const answers = check.isSuccess;

  useEffect(() => {
    // The events tell it too: this is for when one gets lost.
    const id = setInterval(
      () => void queries.invalidateQueries({ queryKey: agentKeys.profiles }),
      4000,
    );
    return () => clearInterval(id);
  }, [queries]);

  if (!clients) return null;
  const lost = !status?.linked || !profile;
  return (
    <div>
      <Back onClick={onDone} />
      <h3 className="mb-3 font-display text-lg font-semibold">
        {came ? `${name} è collegato` : `Colleghiamo ${name}`}
      </h3>
      <Steps now={3} />
      <ol className="divide-y rounded-xl border" aria-live="polite">
        <Item
          tick={lost ? "problem" : "done"}
          title={lost ? "Il collegamento non c'è" : `Flymail è nella configurazione di ${name}`}
        >
          {lost
            ? "Il profilo è stato eliminato, o il programma ha perso la configurazione. Torna indietro e collegalo di nuovo."
            : "Non devi copiare nulla."}
        </Item>
        <Item
          tick={check.isError ? "problem" : answers ? "done" : lost ? "later" : "now"}
          title="Flymail risponde"
        >
          {check.isError && (
            <>
              {explain(check.error)}{" "}
              <button className="font-medium text-primary" onClick={() => void check.refetch()}>
                Riprova
              </button>
            </>
          )}
          {check.data &&
            `Prova riuscita: ${check.data.tools} strumenti, ${check.data.accounts === 1 ? "un account" : `${check.data.accounts} account`}.`}
        </Item>
        <Item
          tick={came ? "done" : restarting ? "now" : problem ? "problem" : "later"}
          title={
            came
              ? open
                ? "Claude è collegato adesso"
                : "Claude si è collegato"
              : desktop
                ? status?.running === false
                  ? "Apri Claude"
                  : "Riavvia Claude"
                : "Apri una nuova sessione di Claude Code"
          }
        >
          {!came &&
            (desktop ? (
              <>
                {status?.running === false
                  ? "Appena si apre, si collega da solo."
                  : "Claude legge la configurazione solo quando parte. Se sta lavorando a qualcosa, prima lascialo finire."}
                {isMac ? (
                  <div className="mt-2.5">
                    <Button
                      size="sm"
                      disabled={restarting || lost}
                      onClick={() => {
                        setRestarting(true);
                        setProblem(null);
                        void api.agents
                          .restartClaude()
                          .catch((e: unknown) => setProblem(explain(e)))
                          .finally(() => setRestarting(false));
                      }}
                    >
                      <RefreshCw className={cn(restarting && "animate-spin")} />
                      {restarting
                        ? "Un momento…"
                        : status?.running === false
                          ? "Apri Claude"
                          : "Riavvia Claude"}
                    </Button>
                  </div>
                ) : (
                  <p className="mt-1.5">
                    Clic destro sull'icona di Claude vicino all'orologio → <b>Esci</b>, poi
                    riaprilo: chiudere la finestra non basta.
                  </p>
                )}
                {problem && <p className="mt-2 text-destructive">{problem}</p>}
              </>
            ) : (
              "Le sessioni già aperte non vedono Flymail: chiudile e riaprile, oppure scrivi /mcp per controllare."
            ))}
        </Item>
        <Item tick={did ? "done" : "later"} title={did ? `Funziona: «${did}»` : "Prova a chiedere"}>
          {did ? (
            "Trovi tutto quello che fa nella scheda Attività."
          ) : (
            <>
              {desktop ? "In una nuova chat di Claude" : "In Claude Code"} scrivi, per esempio:
              <CopyLine text={FIRST_QUESTION} />
              <p className="mt-2">
                La prima volta anche Claude ti chiede se può usare Flymail: scegli «Consenti
                sempre», altrimenti lo chiederà ogni volta.
              </p>
            </>
          )}
        </Item>
      </ol>
      {came && !did && (
        <p className="mt-3 flex items-start gap-2 text-xs leading-5 text-muted-foreground">
          <AlarmClock className="mt-0.5 size-3.5 shrink-0" /> Puoi anche chiudere: il collegamento
          resta.
        </p>
      )}
      <Button className="mt-5" variant={came ? "default" : "outline"} onClick={onDone}>
        {came ? "Fatto" : "Finisco dopo"}
      </Button>
    </div>
  );
}
