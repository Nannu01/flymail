/** Settings → Account → Connessione: servers, legacy mode, diagnostics (docs/SECURITY.md §3). */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, Fingerprint, Loader2, Stethoscope, X } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import {
  LegacyFields,
  ProblemPanel,
  ServerFields,
  TlsFacts,
} from "@/features/accounts/server-fields";
import {
  PURPOSE,
  VERSION,
  commandErrorText,
  fingerprint,
  weaknessText,
  type Probe,
  type Problem,
  type Server,
  type Servers,
  type TlsReport,
} from "@/features/accounts/servers";
import { mailKeys, refreshAccounts } from "@/features/mail/data";
import type { Account } from "@/features/mail/types";
import type { AccountServers_Serialize, DavServers, Protocol } from "@/lib/bindings";
import { api } from "@/lib/tauri";

export type ConnectionTab = "servers" | "dav" | "diagnostics";

export function ConnectionDialog({
  account,
  tab = "servers",
  onClose,
}: {
  account: Account;
  tab?: ConnectionTab;
  onClose: () => void;
}) {
  const saved = useQuery({
    queryKey: mailKeys.servers(account.id),
    queryFn: () => api.servers.of(account.id),
    gcTime: 0,
  });
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>Connessione di {account.label}</DialogTitle>
          <DialogDescription>I server della posta e come sono protetti.</DialogDescription>
        </DialogHeader>
        {saved.data ? (
          <Connection account={account} tab={tab} saved={saved.data} onClose={onClose} />
        ) : saved.isError ? (
          <p className="text-sm text-destructive">{commandErrorText(saved.error)}</p>
        ) : (
          <Loader2 className="mx-auto my-6 size-6 animate-spin text-primary" />
        )}
      </DialogContent>
    </Dialog>
  );
}

function Connection({
  account,
  tab,
  saved,
  onClose,
}: {
  account: Account;
  tab: ConnectionTab;
  saved: AccountServers_Serialize;
  onClose: () => void;
}) {
  const client = useQueryClient();
  const [servers, setServers] = useState<Servers>({
    imap: saved.imap.config,
    smtp: saved.smtp.config,
  });
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<Problem | null>(null);
  const [error, setError] = useState<string | null>(null);

  const done = () => {
    refreshAccounts(client);
    void client.invalidateQueries({ queryKey: mailKeys.servers(account.id) });
  };
  const save = async (use: Servers) => {
    setBusy(true);
    setProblem(null);
    setError(null);
    setServers(use);
    try {
      const outcome = await api.servers.connect({
        account: account.id,
        email: account.email,
        displayName: account.displayName,
        label: account.label,
        color: account.color,
        ...use,
        password,
        smtpPassword: null,
        services: null,
      });
      if (outcome.problem) setProblem(outcome.problem);
      else {
        done();
        toast.success(`Connessione di ${account.label} aggiornata`);
        onClose();
      }
    } catch (e) {
      setError(commandErrorText(e));
    } finally {
      setBusy(false);
    }
  };
  const accept = async (p: Problem) => {
    setBusy(true);
    try {
      await api.servers.acceptKey(account.id, p.protocol, p.found!.spkiSha256!);
      setProblem(null);
      done();
      toast.success("Nuova chiave ricordata");
    } catch (e) {
      setError(commandErrorText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Tabs defaultValue={tab}>
      <TabsList>
        <TabsTrigger value="servers">Server</TabsTrigger>
        {account.provider === "imap" && <TabsTrigger value="dav">Calendari e contatti</TabsTrigger>}
        <TabsTrigger value="diagnostics">Diagnostica</TabsTrigger>
      </TabsList>
      <TabsContent value="servers">
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void save(servers);
          }}
        >
          <div className="-mx-1 flex max-h-[55vh] flex-col gap-5 overflow-y-auto px-1 py-3">
            {(["imap", "smtp"] as const).map((p) => (
              <div key={p} className="flex flex-col gap-2.5">
                <ServerFields
                  protocol={p}
                  value={servers[p]}
                  onChange={(s) => setServers({ ...servers, [p]: s })}
                />
                <LegacyFields
                  value={servers[p].legacy}
                  onChange={(legacy) => setServers({ ...servers, [p]: { ...servers[p], legacy } })}
                />
              </div>
            ))}
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="connection-password">Password</Label>
              <Input
                id="connection-password"
                type="password"
                autoComplete="off"
                placeholder="Lascia vuoto per non cambiarla"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
              />
            </div>
            {problem?.kind === "keyChanged" && problem.found?.spkiSha256 ? (
              <NewKey problem={problem} busy={busy} onAccept={() => void accept(problem)} />
            ) : (
              problem && (
                <ProblemPanel
                  problem={problem}
                  busy={busy}
                  apple={account.provider === "icloud"}
                  onLegacy={(legacy) =>
                    void save({
                      ...servers,
                      [problem.protocol]: { ...servers[problem.protocol], legacy },
                    })
                  }
                />
              )
            )}
            {error && <p className="text-sm text-destructive">{error}</p>}
          </div>
          <DialogFooter>
            <Button type="submit" disabled={busy}>
              {busy && <Loader2 className="animate-spin" />}
              {busy ? "Provo il collegamento…" : "Prova e salva"}
            </Button>
          </DialogFooter>
        </form>
      </TabsContent>
      <TabsContent value="dav">
        <DavFields account={account} />
      </TabsContent>
      <TabsContent value="diagnostics" className="max-h-[65vh] overflow-y-auto">
        <div className="flex flex-col divide-y">
          {(["imap", "smtp"] as const).map((p) => (
            <Diagnostics key={p} protocol={p} server={saved[p].config} report={saved[p].report} />
          ))}
        </div>
      </TabsContent>
    </Tabs>
  );
}

/** Calendars and contacts of a provider that is neither Google nor iCloud: optional. */
function DavFields({ account }: { account: Account }) {
  const client = useQueryClient();
  const saved = useQuery({
    queryKey: mailKeys.dav(account.id),
    queryFn: () => api.calendar.servers(account.id),
  });
  const [draft, setDraft] = useState<Partial<DavServers>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const value = { calendars: "", contacts: "", ...saved.data, ...draft };
  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      await api.calendar.saveServers(account.id, value);
      setDraft({});
      await saved.refetch();
      for (const key of ["calendar", "contacts", "pim"])
        void client.invalidateQueries({ queryKey: [key] });
      toast.success("Indirizzi salvati");
    } catch (e) {
      setError(commandErrorText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <form
      className="flex flex-col gap-4 py-3"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <p className="text-xs text-muted-foreground">
        Se il tuo provider offre calendari (CalDAV) e contatti (CardDAV), scrivi qui i loro
        indirizzi: li trovi nelle sue pagine di aiuto. Uso lo stesso nome utente e la stessa
        password della posta. Lascia vuoto quello che non c'è.
      </p>
      {(
        [
          ["calendars", "Server dei calendari"],
          ["contacts", "Server dei contatti"],
        ] as const
      ).map(([key, label]) => (
        <div key={key} className="flex flex-col gap-1.5">
          <Label htmlFor={`dav-${key}`}>{label}</Label>
          <Input
            id={`dav-${key}`}
            autoComplete="off"
            spellCheck={false}
            placeholder="https://dav.esempio.it"
            disabled={!saved.data}
            value={value[key]}
            onChange={(e) => setDraft({ ...draft, [key]: e.target.value })}
          />
        </div>
      ))}
      {error && <p className="text-sm text-destructive">{error}</p>}
      <DialogFooter>
        <Button type="submit" disabled={busy || !saved.data}>
          {busy && <Loader2 className="animate-spin" />}
          {busy ? "Provo il collegamento…" : "Prova e salva"}
        </Button>
      </DialogFooter>
    </form>
  );
}

function NewKey({
  problem,
  busy,
  onAccept,
}: {
  problem: Problem;
  busy: boolean;
  onAccept: () => void;
}) {
  return (
    <div
      role="alert"
      className="flex flex-col gap-2 rounded-[10px] bg-destructive/10 px-3 py-2.5 text-sm"
    >
      <p className="flex gap-2 font-medium">
        <Fingerprint className="mt-0.5 size-4 shrink-0" strokeWidth={1.75} />
        La chiave del server non è più quella ricordata
      </p>
      <p className="text-xs text-muted-foreground">
        Succede quando il gestore rinnova il certificato, ma anche se qualcuno si mette in mezzo.
        Accettala solo se te l'aspettavi, meglio da una rete di cui ti fidi.
      </p>
      <p className="font-mono text-xs [overflow-wrap:anywhere]">
        {fingerprint(problem.found!.spkiSha256!)}
      </p>
      <Button
        type="button"
        size="sm"
        variant="outline"
        className="self-start"
        disabled={busy}
        onClick={onAccept}
      >
        Accetta la nuova chiave
      </Button>
    </div>
  );
}

function Diagnostics({
  protocol,
  server,
  report,
}: {
  protocol: Protocol;
  server: Server;
  report: TlsReport | null;
}) {
  const [probe, setProbe] = useState<Probe | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      setProbe(await api.servers.probe(server, protocol));
    } catch (e) {
      setError(commandErrorText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <section className="flex flex-col gap-3 py-4 first:pt-2">
      <div className="flex items-center justify-between gap-4">
        <div className="min-w-0">
          <p className="text-sm font-medium">{PURPOSE[protocol]}</p>
          <p className="truncate text-xs text-muted-foreground">
            {server.host}:{server.port}
            {report && ` · ${new Date(report.at).toLocaleString("it-IT")}`}
          </p>
        </div>
        <Button size="sm" variant="outline" disabled={busy} onClick={() => void run()}>
          {busy ? <Loader2 className="animate-spin" /> : <Stethoscope />} Esegui sonda
        </Button>
      </div>
      {report ? (
        <TlsFacts report={report} />
      ) : (
        <p className="text-xs text-muted-foreground">Nessuna connessione ancora riuscita.</p>
      )}
      {error && <p className="text-sm text-destructive">{error}</p>}
      {probe && (
        <div className="flex flex-col gap-2 rounded-[10px] border px-3 py-2.5 text-xs">
          <p className="font-medium">
            {probe.modern
              ? server.legacy
                ? "Il server accetta le connessioni moderne: puoi disattivare la modalità legacy."
                : "Il server accetta le connessioni moderne."
              : weaknessText(probe)}
          </p>
          <ul className="flex flex-col gap-1">
            {probe.attempts.map((a, i) => (
              <li key={i} className="flex gap-2">
                {a.ok ? (
                  <Check className="size-3.5 shrink-0 text-success" />
                ) : (
                  <X className="size-3.5 shrink-0 text-destructive" />
                )}
                <span className="w-36 shrink-0">
                  {a.version ? `${VERSION[a.version]}, livello ${a.secLevel}` : "Moderna"}
                </span>
                <span className="min-w-0 truncate text-muted-foreground" title={a.error ?? ""}>
                  {a.ok ? "Funziona" : a.error}
                </span>
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}
