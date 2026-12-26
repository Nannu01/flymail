/** Settings → Agenti (MCP) (docs/MCP.md, docs/UI_SPEC.md §12 and §13). */
import { useQueryClient } from "@tanstack/react-query";
import {
  Activity as ActivityIcon,
  AppWindow,
  Bot,
  Cable,
  ChevronRight,
  EthernetPort,
  Hourglass,
  KeyRound,
  OctagonX,
  Plug,
  Plus,
  RefreshCw,
  Server as ServerIcon,
  SquareTerminal,
  Stethoscope,
  Trash2,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Row } from "@/features/settings/row";
import type { AgentClient, AgentProfile_Serialize, ServerStatus_Serialize } from "@/lib/bindings";
import { isMac } from "@/lib/platform";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { Activity } from "./activity";
import { CLIENTS } from "./clients";
import { Connect, Connection } from "./connect";
import { useClients, useProfiles, useServer, useStopAgents } from "./data";
import { LEVELS } from "./levels";
import { ProfileEditor } from "./profile-editor";
import { TokenView } from "./token-view";

type View =
  | { kind: "list" }
  | { kind: "connect" }
  | { kind: "link"; client: AgentClient }
  | { kind: "edit"; id: number }
  | { kind: "token"; name: string; token: string };

const day = new Intl.DateTimeFormat("it-IT", { day: "numeric", month: "long", year: "numeric" });

export function AgentsSection() {
  const [view, setView] = useState<View>({ kind: "list" });
  const top = useRef<HTMLDivElement>(null);
  // Each page starts from its top, wherever the button that opened it was.
  useEffect(() => {
    // Not returned: in new browsers it is a promise, which React would take for a clean-up.
    top.current?.scrollIntoView?.({ block: "start" });
  }, [view.kind]);
  return (
    <div ref={top} className="scroll-mt-28">
      <Page view={view} setView={setView} />
    </div>
  );
}

function Page({ view, setView }: { view: View; setView: (v: View) => void }) {
  const profiles = useProfiles().data ?? [];
  const clients = useClients() ?? [];
  const client = useQueryClient();
  const back = () => setView({ kind: "list" });
  const refresh = () => client.invalidateQueries({ queryKey: ["agents"] });
  const failed = () => {
    toast.error("Non sono riuscito a salvare il profilo");
  };

  if (view.kind === "token") return <TokenView name={view.name} token={view.token} onDone={back} />;
  if (view.kind === "connect")
    return (
      <Connect
        onBack={back}
        onLinked={(client) => setView({ kind: "link", client })}
        onToken={(name, token) => setView({ kind: "token", name, token })}
      />
    );
  if (view.kind === "link") return <Connection client={view.client} onDone={back} />;
  const editing = view.kind === "edit" ? profiles.find((p) => p.id === view.id) : undefined;
  if (editing)
    return (
      <ProfileEditor
        key={editing.id}
        title={editing.settings.name}
        initial={editing.settings}
        saveLabel="Salva"
        onBack={back}
        onSave={(p) =>
          api.agents
            .save(editing.id, p)
            .then(async () => {
              await refresh();
              toast.success("Profilo salvato: vale da subito");
              back();
            })
            .catch(failed)
        }
      >
        <LinkedTo profile={editing.id} onOpen={(client) => setView({ kind: "link", client })} />
        <TokenActions
          profile={editing}
          linked={clients.some((c) => c.linked && c.profile === editing.id)}
          onToken={(token) => {
            void refresh();
            setView({ kind: "token", name: editing.settings.name, token });
          }}
          onRevoked={() => {
            void refresh();
            back();
          }}
        />
      </ProfileEditor>
    );

  return (
    <div>
      <p className="-mt-3 mb-5 text-sm leading-6 text-muted-foreground">
        Collega agenti come Claude a posta, calendario e contatti. Ogni agente ha un profilo con i
        permessi che scegli tu, e tutto quello che fa resta scritto.
      </p>
      <Tabs defaultValue="profiles">
        <TabsList>
          <TabsTrigger value="profiles" className="px-4">
            <Bot /> Profili
          </TabsTrigger>
          <TabsTrigger value="activity" className="px-4">
            <ActivityIcon /> Attività
          </TabsTrigger>
          <TabsTrigger value="server" className="px-4">
            <Cable /> Connessione
          </TabsTrigger>
        </TabsList>
        <TabsContent value="profiles" className="pt-3">
          <Profiles
            profiles={profiles}
            onNew={() => setView({ kind: "connect" })}
            onLink={(client) => setView({ kind: "link", client })}
            onOpen={(id) => setView({ kind: "edit", id })}
          />
        </TabsContent>
        <TabsContent value="activity" className="pt-3">
          <Activity />
        </TabsContent>
        <TabsContent value="server">
          <Server />
        </TabsContent>
      </Tabs>
    </div>
  );
}

function Profiles({
  profiles,
  onNew,
  onLink,
  onOpen,
}: {
  profiles: AgentProfile_Serialize[];
  onNew: () => void;
  onLink: (client: AgentClient) => void;
  onOpen: (id: number) => void;
}) {
  const client = useQueryClient();
  const clients = useClients() ?? [];
  const stop = useStopAgents();
  if (profiles.length === 0)
    return (
      <div className="flex flex-col items-center gap-3 rounded-xl border border-dashed px-6 py-10 text-center">
        <Bot className="size-7 text-muted-foreground" strokeWidth={1.5} />
        <p className="max-w-sm text-sm text-muted-foreground">
          Nessun agente collegato. Scegli il programma e quanta libertà dargli: alla configurazione
          di Claude pensa Flymail.
        </p>
        <Button size="sm" onClick={onNew}>
          <Plug /> Collega Claude
        </Button>
      </div>
    );
  const suspend = (id: number, suspended: boolean) =>
    void api.agents
      .suspend(id, suspended)
      .catch(() => toast.error("Non sono riuscito a cambiare il profilo"))
      .finally(() => void client.invalidateQueries({ queryKey: ["agents"] }));
  return (
    <div>
      <ul className="divide-y rounded-xl border">
        {profiles.map((p) => {
          const uses = clients.filter((c) => c.linked && c.profile === p.id);
          const level = LEVELS.find((l) => l.id === p.settings.level)!;
          const pending = p.seen ? undefined : uses.find((c) => c.running !== false);
          return (
            <li key={p.id} className="flex items-center gap-3 px-3 py-2.5">
              <span
                className={cn(
                  "flex size-9 shrink-0 items-center justify-center rounded-lg",
                  p.suspended ? "bg-muted text-muted-foreground" : "bg-primary/10 text-primary",
                )}
              >
                <Bot className="size-[18px]" strokeWidth={1.75} />
              </span>
              <button
                onClick={() => onOpen(p.id)}
                className="group flex min-w-0 flex-1 items-center gap-2 text-left"
              >
                <span className="min-w-0 flex-1">
                  <span className="flex items-center gap-2 text-sm font-medium">
                    <span className="truncate">{p.settings.name}</span>
                    {p.seen?.open && !p.suspended && (
                      <span className="flex shrink-0 items-center gap-1 text-[11px] font-medium text-success">
                        <span className="size-1.5 rounded-full bg-success" /> Collegato
                      </span>
                    )}
                  </span>
                  <span className="flex items-center gap-1 text-xs text-muted-foreground">
                    {!p.suspended && <level.icon className="size-3 shrink-0" strokeWidth={2} />}
                    <span className="truncate">
                      {p.suspended ? "Sospeso" : level.label}
                      {p.settings.grants.length > 0 && " · con eccezioni"} ·{" "}
                      {p.lastUsedAt === null ? "mai usato" : `usato il ${day.format(p.lastUsedAt)}`}
                    </span>
                  </span>
                </span>
                <ChevronRight className="size-4 text-muted-foreground transition-transform group-hover:translate-x-0.5" />
              </button>
              {pending && !p.suspended && p.lastUsedAt === null && (
                <Button variant="outline" size="sm" onClick={() => onLink(pending.client)}>
                  Completa
                </Button>
              )}
              <Switch
                checked={!p.suspended}
                aria-label={`${p.settings.name} attivo`}
                onCheckedChange={(on) => suspend(p.id, !on)}
              />
            </li>
          );
        })}
      </ul>
      <div className="mt-3 flex items-center gap-2">
        <Button variant="outline" size="sm" onClick={onNew}>
          <Plus /> Collega un agente
        </Button>
        {profiles.some((p) => !p.suspended) && (
          <Button
            variant="ghost"
            size="sm"
            className="ml-auto text-destructive hover:text-destructive"
            onClick={stop}
          >
            <OctagonX /> Interrompi tutti
          </Button>
        )}
      </div>
    </div>
  );
}

/** The programs that use a profile, and whether they come in. */
function LinkedTo({ profile, onOpen }: { profile: number; onOpen: (client: AgentClient) => void }) {
  const clients = (useClients() ?? []).filter((c) => c.linked && c.profile === profile);
  if (clients.length === 0) return null;
  return (
    <div className="mt-8 border-t pt-2">
      {clients.map(({ client }) => (
        <Row
          key={client}
          icon={CLIENTS[client].icon}
          label={CLIENTS[client].name}
          hint="Usa questo profilo: Flymail è già nella sua configurazione."
        >
          <Button variant="outline" size="sm" onClick={() => onOpen(client)}>
            <Stethoscope /> Controlla il collegamento
          </Button>
        </Row>
      ))}
    </div>
  );
}

function TokenActions({
  profile,
  linked,
  onToken,
  onRevoked,
}: {
  profile: AgentProfile_Serialize;
  linked: boolean;
  onToken: (token: string) => void;
  onRevoked: () => void;
}) {
  const failed = () => {
    toast.error("Non sono riuscito a cambiare il token");
  };
  return (
    <div className="mt-8 border-t pt-2">
      <Row
        icon={KeyRound}
        label="Token"
        hint={`Comincia con ${profile.tokenPrefix}…, creato il ${day.format(profile.createdAt)}. Con uno nuovo, quello di prima smette subito di funzionare.`}
      >
        <Confirm
          icon={RefreshCw}
          trigger="Nuovo token…"
          title="Creare un nuovo token?"
          text={
            linked
              ? "Flymail lo mette da solo nella configurazione di Claude, che poi va riavviato. Gli altri programmi si scollegano finché non lo aggiorni tu."
              : "Gli agenti che usano quello di adesso si scollegano, finché non metti il nuovo nella loro configurazione."
          }
          action="Crea"
          onConfirm={() =>
            void api.agents
              .rotate(profile.id)
              .then(({ token }) => onToken(token))
              .catch(failed)
          }
        />
      </Row>
      <Row
        icon={Trash2}
        label="Elimina il profilo"
        hint="Il token smette subito di funzionare. L'attività resta."
      >
        <Confirm
          icon={Trash2}
          trigger="Elimina…"
          title={`Eliminare «${profile.settings.name}»?`}
          text="L'agente non potrà più collegarsi. Quello che ha fatto resta nell'attività."
          action="Elimina"
          destructive
          onConfirm={() => void api.agents.revoke(profile.id).then(onRevoked).catch(failed)}
        />
      </Row>
    </div>
  );
}

function Confirm({
  icon: Icon,
  trigger,
  title,
  text,
  action,
  destructive = false,
  onConfirm,
}: {
  icon: typeof Bot;
  trigger: string;
  title: string;
  text: string;
  action: string;
  destructive?: boolean;
  onConfirm: () => void;
}) {
  return (
    <AlertDialog>
      <AlertDialogTrigger asChild>
        <Button
          variant="outline"
          size="sm"
          className={cn(destructive && "text-destructive hover:text-destructive")}
        >
          <Icon /> {trigger}
        </Button>
      </AlertDialogTrigger>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{title}</AlertDialogTitle>
          <AlertDialogDescription>{text}</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Annulla</AlertDialogCancel>
          <AlertDialogAction variant={destructive ? "destructive" : "default"} onClick={onConfirm}>
            {action}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function state(s: ServerStatus_Serialize | undefined, on: boolean, profiles: number) {
  if (!on) return "Spento: gli agenti possono usare solo stdio.";
  if (s?.http) return `Attivo su http://127.0.0.1:${s.http}/mcp, solo da questo computer.`;
  if (s?.httpProblem === "portBusy")
    return "La porta è usata da un altro programma: scegline un'altra.";
  if (s?.httpProblem) return "Non è riuscito a partire.";
  return profiles === 0 ? "Parte quando crei il primo profilo." : "Non attivo.";
}

function Server() {
  const { agents } = useSettings();
  const { setAgents } = useUpdateSettings();
  const server = useServer();
  const profiles = useProfiles().data ?? [];
  const [port, setPort] = useState(String(agents.port));
  const valid = /^\d+$/.test(port) && Number(port) >= 1024 && Number(port) <= 65535;
  const save = () => {
    if (valid && Number(port) !== agents.port) setAgents({ port: Number(port) });
    else setPort(String(agents.port));
  };
  return (
    <div>
      <Row
        icon={ServerIcon}
        label="Server HTTP"
        hint={state(server, agents.http, profiles.length)}
        htmlFor="mcp-http"
      >
        <Switch
          id="mcp-http"
          checked={agents.http}
          onCheckedChange={(http) => setAgents({ http })}
        />
      </Row>
      {agents.http && (
        <Row
          icon={EthernetPort}
          label="Porta"
          hint="Se la cambi, aggiorna anche la configurazione degli agenti."
          htmlFor="mcp-port"
        >
          <Input
            id="mcp-port"
            className="w-24 tabular"
            inputMode="numeric"
            value={port}
            aria-invalid={!valid}
            onChange={(e) => setPort(e.target.value)}
            onBlur={save}
            onKeyDown={(e) => e.key === "Enter" && save()}
          />
        </Row>
      )}
      <Row
        icon={Hourglass}
        label="Tempo per approvare"
        hint="Poi la richiesta scade e l'agente non fa nulla."
      >
        <Select
          value={String(agents.approvalMinutes)}
          onValueChange={(v) => setAgents({ approvalMinutes: Number(v) })}
        >
          <SelectTrigger className="w-36" aria-label="Tempo per approvare">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {[1, 2, 5, 10, 15, 30].map((m) => (
              <SelectItem key={m} value={String(m)}>
                {m === 1 ? "1 minuto" : `${m} minuti`}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </Row>
      <Row
        icon={AppWindow}
        label="Resta attiva quando chiudi la finestra"
        hint={`Flymail continua ${isMac ? "nella barra dei menu" : "nell'area di notifica"}: posta, promemoria e agenti funzionano ancora.`}
        htmlFor="keep-running"
      >
        <Switch
          id="keep-running"
          checked={agents.keepRunning}
          onCheckedChange={(keepRunning) => setAgents({ keepRunning })}
        />
      </Row>
      <Row
        icon={SquareTerminal}
        label="Programma per stdio"
        hint="Lo avviano gli agenti come Claude Desktop. Se Flymail è chiusa, la apre."
      >
        <code className="block max-w-72 font-mono text-xs break-all text-muted-foreground select-all">
          {server?.sidecar}
        </code>
      </Row>
    </div>
  );
}
