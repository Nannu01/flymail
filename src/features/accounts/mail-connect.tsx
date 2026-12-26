/**
 * Connecting a mailbox over IMAP and SMTP: address → servers found by themselves → password.
 * The user sees the servers before the password goes anywhere.
 */
import { useQuery } from "@tanstack/react-query";
import { ChevronDown, ExternalLink, Loader2, Server as ServerIcon } from "lucide-react";
import { useState } from "react";

import { Button } from "@/components/ui/button";
import { DialogFooter } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import type { Account } from "@/features/mail/types";
import type { AccountElsewhere_Serialize } from "@/lib/bindings";
import { mailKeys } from "@/features/mail/data";
import type { AccountColor } from "@/lib/colors";
import { api, openExternal } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { ServicePicker } from "./services";
import { LegacyFields, ProblemPanel, ServerFields } from "./server-fields";
import {
  ALL_SERVICES,
  appleServers,
  commandErrorText,
  emptyServer,
  type Problem,
  type Servers,
} from "./servers";

const APP_PASSWORDS = "https://account.apple.com/account/manage";

export type MailKind = "icloud" | "imap";

/** Reconnecting starts from the saved servers. */
export function MailReconnect({
  target,
  onConnected,
}: {
  target: Account;
  onConnected: (a: Account) => void;
}) {
  const saved = useQuery({
    queryKey: mailKeys.servers(target.id),
    queryFn: () => api.servers.of(target.id),
    gcTime: 0,
  });
  if (saved.isError)
    return <p className="text-sm text-destructive">{commandErrorText(saved.error)}</p>;
  if (!saved.data) return <Loader2 className="mx-auto my-6 size-6 animate-spin text-primary" />;
  return (
    <MailConnect
      kind={target.provider === "icloud" ? "icloud" : "imap"}
      target={target}
      initial={{ imap: saved.data.imap.config, smtp: saved.data.smtp.config }}
      color={target.color}
      onConnected={onConnected}
    />
  );
}

export function MailConnect({
  kind,
  target = null,
  from = null,
  initial = from?.imap && from.smtp ? { imap: from.imap, smtp: from.smtp } : null,
  color,
  onConnected,
  onGoogle,
}: {
  kind: MailKind;
  target?: Account | null;
  from?: AccountElsewhere_Serialize | null;
  initial?: Servers | null;
  color: AccountColor;
  onConnected: (a: Account) => void;
  onGoogle?: () => void;
}) {
  const [services, setServices] = useState(target?.services ?? from?.services ?? ALL_SERVICES);
  const [email, setEmail] = useState(target?.email ?? from?.email ?? "");
  const [password, setPassword] = useState("");
  const [servers, setServers] = useState<Servers | null>(initial);
  const [apple, setApple] = useState(kind === "icloud");
  const [google, setGoogle] = useState(false);
  const [details, setDetails] = useState(false);
  const [busy, setBusy] = useState<"search" | "connect" | null>(null);
  const [problem, setProblem] = useState<Problem | null>(null);
  const [error, setError] = useState<string | null>(null);
  // iCloud's servers are known: address and password go on one page.
  const askPassword = servers !== null || kind === "icloud";

  const search = async () => {
    setBusy("search");
    setError(null);
    setGoogle(false);
    try {
      const found = await api.servers.discover(email.trim());
      if (found.google) {
        setGoogle(true);
        return;
      }
      setApple(found.apple);
      setServers({
        imap: found.imap ?? emptyServer("imap", email.trim()),
        smtp: found.smtp ?? emptyServer("smtp", email.trim()),
      });
      setDetails(!found.imap || !found.smtp);
    } catch (e) {
      setError(commandErrorText(e));
    } finally {
      setBusy(null);
    }
  };

  const connect = async (use: Servers) => {
    setBusy("connect");
    setError(null);
    setProblem(null);
    try {
      const { account, problem: p } = await api.servers.connect({
        account: target?.id ?? null,
        email: email.trim(),
        displayName: target?.displayName ?? from?.displayName ?? "",
        label: target?.label ?? from?.label ?? (apple ? "iCloud" : ""),
        color,
        imap: use.imap,
        smtp: use.smtp,
        password,
        smtpPassword: null,
        services,
      });
      if (account) {
        setPassword("");
        onConnected({ ...account, color: account.color as AccountColor, status: "syncing" });
      } else {
        setServers(use);
        setProblem(p);
        // The answer may be in the servers' settings.
        if (p?.kind === "unreachable") setDetails(true);
      }
    } catch (e) {
      setError(commandErrorText(e));
    } finally {
      setBusy(null);
    }
  };

  const current = servers ?? (kind === "icloud" ? appleServers(email.trim()) : null);

  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        if (askPassword && current) void connect(current);
        else void search();
      }}
    >
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="mail-address">Indirizzo email</Label>
        <Input
          id="mail-address"
          type="email"
          autoFocus={target === null}
          autoComplete="off"
          spellCheck={false}
          disabled={target !== null || busy !== null}
          placeholder={kind === "icloud" ? "nome@icloud.com" : "nome@esempio.it"}
          value={email}
          onChange={(e) => {
            setEmail(e.target.value);
            // Another address, other servers.
            setServers(null);
            setProblem(null);
            setGoogle(false);
          }}
        />
      </div>

      {/* The servers of the others are found later: the mail comes first. */}
      {kind === "icloud" && target === null && (
        <div className="flex flex-col gap-1.5">
          <Label>Che cosa vuoi usare</Label>
          <ServicePicker value={services} onChange={setServices} disabled={busy !== null} />
          {!services.mail && (
            <span className="text-xs text-muted-foreground">
              Senza posta va bene anche un Apple ID con un indirizzo di un altro provider.
            </span>
          )}
        </div>
      )}

      {google && (
        <div className="flex items-center justify-between gap-3 rounded-[10px] bg-hover px-3 py-2.5 text-sm">
          Questa casella è di Google: si collega dal browser, senza password.
          <Button type="button" size="sm" onClick={onGoogle}>
            Usa Google
          </Button>
        </div>
      )}

      {servers && (
        <div className="rounded-[10px] border">
          <button
            type="button"
            aria-expanded={details}
            onClick={() => setDetails((d) => !d)}
            className="flex w-full items-center gap-2.5 px-3 py-2 text-left"
          >
            <ServerIcon className="size-4 shrink-0 text-muted-foreground" strokeWidth={1.75} />
            <span className="min-w-0 flex-1 truncate text-xs text-muted-foreground">
              {servers.imap.host && servers.smtp.host
                ? `${servers.imap.host} · ${servers.smtp.host}`
                : "Non ho trovato i server: inseriscili a mano"}
            </span>
            <ChevronDown
              className={cn("size-4 text-muted-foreground transition", details && "rotate-180")}
            />
          </button>
          {details && (
            <div className="flex max-h-[45vh] flex-col gap-4 overflow-y-auto border-t px-3 py-3">
              {(["imap", "smtp"] as const).map((p) => (
                <div key={p} className="flex flex-col gap-2.5">
                  <ServerFields
                    protocol={p}
                    value={servers[p]}
                    onChange={(s) => setServers({ ...servers, [p]: s })}
                  />
                  {servers[p].legacy && (
                    <LegacyFields
                      value={servers[p].legacy}
                      onChange={(legacy) =>
                        setServers({ ...servers, [p]: { ...servers[p], legacy } })
                      }
                    />
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {askPassword && (
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="mail-password">{apple ? "Password per l'app" : "Password"}</Label>
          <Input
            id="mail-password"
            type="password"
            autoFocus={kind === "imap"}
            autoComplete="off"
            disabled={busy !== null}
            placeholder={apple ? "xxxx-xxxx-xxxx-xxxx" : undefined}
            value={password}
            onChange={(e) => setPassword(e.target.value)}
          />
          <span className="text-xs text-muted-foreground">
            {apple ? (
              <>
                Non è quella dell'Apple ID: si crea in <i>Accesso e sicurezza</i> →{" "}
                <i>Password per le app</i>.{" "}
                <button
                  type="button"
                  className="inline-flex items-center gap-1 font-medium text-primary hover:underline"
                  onClick={() => openExternal(APP_PASSWORDS)}
                >
                  Apri la pagina di Apple <ExternalLink className="size-3" />
                </button>
              </>
            ) : (
              "Resta nel Portachiavi del sistema, mai nel database o nei log."
            )}
          </span>
        </div>
      )}

      {problem && (
        <ProblemPanel
          problem={problem}
          busy={busy !== null}
          apple={apple}
          onLegacy={(legacy) => {
            if (!current) return;
            const p = problem.protocol;
            void connect({ ...current, [p]: { ...current[p], legacy } });
          }}
        />
      )}
      {error && <p className="text-sm text-destructive">{error}</p>}

      <DialogFooter>
        <Button
          type="submit"
          disabled={
            busy !== null ||
            !email.includes("@") ||
            (askPassword && !password) ||
            (servers !== null && (!servers.imap.host || !servers.smtp.host))
          }
        >
          {busy && <Loader2 className="animate-spin" />}
          {busy === "search"
            ? "Cerco i server…"
            : busy === "connect"
              ? "Provo il collegamento…"
              : askPassword
                ? "Collega"
                : "Continua"}
        </Button>
      </DialogFooter>
    </form>
  );
}
