/**
 * "Aggiungi account" (docs/UI_SPEC.md §13): provider → credentials → sign-in → name and color.
 */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, Cloud, ExternalLink, Loader2, Mail, Server } from "lucide-react";
import { useEffect, useState } from "react";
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
import { mailKeys, refreshAccounts, useAccounts } from "@/features/mail/data";
import { useMail } from "@/features/mail/store";
import type { Account } from "@/features/mail/types";
import { finishPairing } from "@/features/devices/pairing";
import { ScanButton } from "@/features/devices/scan";
import { isPhone, KEPT } from "@/lib/platform";
import type { AccountElsewhere_Serialize, CommandError } from "@/lib/bindings";
import { nextFreeColor, type AccountColor } from "@/lib/colors";
import { api, openExternal } from "@/lib/tauri";

import { ColorPicker } from "./color-picker";
import { googleErrorText } from "./google-errors";
import { ALL_SERVICES } from "./servers";
import { ServicePicker } from "./services";
import { MailConnect, MailReconnect, type MailKind } from "./mail-connect";

const GUIDE_URL = "https://github.com/Nannu01/flymail/blob/main/docs/SETUP_GOOGLE.md";

type Step = "provider" | "client" | "signin" | "mail" | "appearance";

const PROVIDERS = [
  { id: "google", label: "Google", detail: "Accesso dal browser", icon: Mail },
  { id: "icloud", label: "iCloud", detail: "Con una password per le app", icon: Cloud },
  { id: "imap", label: "IMAP", detail: "Qualsiasi altro indirizzo", icon: Server },
] as const;

export function AccountWizard() {
  const { open, reconnect, from } = useMail((s) => s.wizard);
  const close = useMail((s) => s.closeWizard);
  return (
    <Dialog open={open} onOpenChange={(o) => !o && close()}>
      <DialogContent className="sm:max-w-md">
        {open && (
          // The code of a computer, read from the first step, starts it again with an account.
          <Wizard
            key={from?.key ?? reconnect ?? "new"}
            reconnect={reconnect}
            from={from}
            onDone={close}
          />
        )}
      </DialogContent>
    </Dialog>
  );
}

function Wizard({
  reconnect,
  from,
  onDone,
}: {
  reconnect: number | null;
  /** An account another device already has: only the sign-in is missing. */
  from: AccountElsewhere_Serialize | null;
  onDone: () => void;
}) {
  const client = useQueryClient();
  const { accounts } = useAccounts();
  const target = accounts.find((a) => a.id === reconnect) ?? null;
  const google = useQuery({ queryKey: mailKeys.googleClient, queryFn: api.accounts.googleClient });
  const [step, setStep] = useState<Step>(
    (target ?? from) ? ((target ?? from)?.provider === "gmail" ? "signin" : "mail") : "provider",
  );
  const [kind, setKind] = useState<MailKind>(from?.provider === "icloud" ? "icloud" : "imap");
  const [connected, setConnected] = useState<Account | null>(null);

  // Reconnecting without a saved client (e.g. after removing it) starts from the client.
  const current: Step = step === "signin" && google.data && !google.data.saved ? "client" : step;

  const toGoogle = () => setStep(google.data?.saved ? "signin" : "client");
  const afterConnect = (account: Account) => {
    refreshAccounts(client);
    // The first step may have been the code of a computer.
    if (isPhone) void finishPairing(client);
    if (target) {
      toast.success(`${target.label} è di nuovo collegato`);
      onDone();
      return;
    }
    if (from) {
      // Name, color and the rest come from the other device.
      toast.success(`${from.label} collegato`);
      void api.devices.now().catch(() => {});
      onDone();
      return;
    }
    setConnected(account);
    setStep("appearance");
  };

  return (
    <>
      <DialogHeader>
        <DialogTitle>
          {target
            ? `Ricollega ${target.label}`
            : from
              ? `Collega ${from.label}`
              : "Aggiungi account"}
        </DialogTitle>
        <DialogDescription>
          {current === "provider" && "Scegli da dove vengono posta, calendari e contatti."}
          {current === "client" && "Il collegamento usa il tuo progetto Google Cloud."}
          {current === "signin" && "L'accesso avviene nel browser, sulla pagina di Google."}
          {current === "mail" &&
            (target
              ? "Controlla i server e inserisci di nuovo la password."
              : kind === "icloud"
                ? "Servono il tuo indirizzo iCloud e una password per le app."
                : "Basta l'indirizzo: i server li cerco io.")}
          {current === "appearance" && "Scegli come riconoscere l'account nell'app."}
        </DialogDescription>
      </DialogHeader>
      {current === "provider" && (
        <ProviderStep
          onGoogle={toGoogle}
          onMail={(k) => {
            setKind(k);
            setStep("mail");
          }}
          loading={google.isLoading}
        />
      )}
      {current === "client" && (
        <ClientStep
          onSaved={() => {
            void client.invalidateQueries({ queryKey: mailKeys.googleClient });
            setStep("signin");
          }}
        />
      )}
      {current === "signin" && (
        <SignInStep
          target={target}
          from={from}
          usedColors={accounts.map((a) => a.color)}
          onConnected={afterConnect}
          onChangeClient={() => setStep("client")}
        />
      )}
      {current === "mail" &&
        (target ? (
          <MailReconnect target={target} onConnected={afterConnect} />
        ) : (
          <MailConnect
            kind={kind}
            from={from}
            color={(from?.color as AccountColor) ?? nextFreeColor(accounts.map((a) => a.color))}
            onConnected={afterConnect}
            onGoogle={toGoogle}
          />
        ))}
      {current === "appearance" && connected && (
        <AppearanceStep account={connected} onDone={onDone} />
      )}
    </>
  );
}

function ProviderStep({
  onGoogle,
  onMail,
  loading,
}: {
  onGoogle: () => void;
  onMail: (kind: MailKind) => void;
  loading: boolean;
}) {
  return (
    <div className="flex flex-col gap-1.5">
      {isPhone && (
        <div className="mb-2 flex flex-col gap-3 rounded-[10px] bg-hover p-3">
          <p className="text-xs leading-5 text-muted-foreground">
            Usi già Flymail sul computer? Lì apri Impostazioni → Dispositivi → Collega il telefono:
            qui arrivano preferenze, firme e account, manca solo l'accesso.
          </p>
          <ScanButton />
        </div>
      )}
      {PROVIDERS.map(({ id, label, detail, icon: Icon }) => (
        <button
          key={id}
          disabled={id === "google" && loading}
          onClick={() => (id === "google" ? onGoogle() : onMail(id))}
          className="flex items-center gap-3 rounded-[10px] border px-3 py-2.5 text-left transition-colors hover:bg-hover"
        >
          <Icon className="size-5 text-primary" strokeWidth={1.75} />
          <span className="min-w-0 flex-1">
            <span className="block text-sm font-medium">{label}</span>
            <span className="block text-xs text-muted-foreground">{detail}</span>
          </span>
        </button>
      ))}
    </div>
  );
}

function ClientStep({ onSaved }: { onSaved: () => void }) {
  const [id, setId] = useState("");
  const [secret, setSecret] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      await api.accounts.saveGoogleClient(id, secret);
      setSecret("");
      onSaved();
    } catch (e) {
      setError(googleErrorText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <p className="text-sm text-muted-foreground">
        Crea un client OAuth di tipo <b>App desktop</b> nella Google Cloud Console e incolla qui ID
        e secret. Si fa una volta sola e vale per tutti i tuoi account Google.{" "}
        <button
          type="button"
          className="inline-flex items-center gap-1 font-medium text-primary hover:underline"
          onClick={() => openExternal(GUIDE_URL)}
        >
          Guida passo passo <ExternalLink className="size-3" />
        </button>
      </p>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="google-client-id">ID client</Label>
        <Input
          id="google-client-id"
          autoComplete="off"
          spellCheck={false}
          placeholder="123456-abc.apps.googleusercontent.com"
          value={id}
          onChange={(e) => setId(e.target.value)}
        />
      </div>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="google-client-secret">Client secret</Label>
        <Input
          id="google-client-secret"
          type="password"
          autoComplete="off"
          spellCheck={false}
          placeholder="GOCSPX-…"
          value={secret}
          onChange={(e) => setSecret(e.target.value)}
        />
        <span className="text-xs text-muted-foreground">{KEPT}</span>
      </div>
      {error && <p className="text-sm text-destructive">{error}</p>}
      <DialogFooter>
        <Button type="submit" disabled={busy || !id.trim() || !secret.trim()}>
          {busy && <Loader2 className="animate-spin" />} Salva e continua
        </Button>
      </DialogFooter>
    </form>
  );
}

function SignInStep({
  target,
  from,
  usedColors,
  onConnected,
  onChangeClient,
}: {
  target: Account | null;
  from: AccountElsewhere_Serialize | null;
  usedColors: AccountColor[];
  onConnected: (a: Account) => void;
  onChangeClient: () => void;
}) {
  const [waiting, setWaiting] = useState(false);
  const [services, setServices] = useState(target?.services ?? from?.services ?? ALL_SERVICES);
  const [error, setError] = useState<string | null>(null);
  const start = async () => {
    setWaiting(true);
    setError(null);
    try {
      const a = await api.accounts.connectGoogle(
        target?.id ?? null,
        from?.label ?? "Gmail",
        from?.color ?? nextFreeColor(usedColors),
        services,
      );
      onConnected({ ...a, color: a.color as AccountColor, status: "syncing" });
    } catch (e) {
      if ((e as CommandError | undefined)?.kind !== "googleCancelled") setError(googleErrorText(e));
    } finally {
      setWaiting(false);
    }
  };
  // Closing the dialog while waiting stops the consent.
  useEffect(() => () => void api.accounts.cancelGoogle(), []);

  return (
    <div className="flex flex-col gap-4">
      {waiting ? (
        <div className="flex flex-col items-center gap-3 py-4 text-center">
          <Loader2 className="size-7 animate-spin text-primary" />
          <p className="text-sm">Completa l'accesso nella pagina di Google che si è aperta.</p>
          <p className="max-w-80 text-xs text-muted-foreground">
            Se Google avvisa che l'app non è verificata, scegli <i>Avanzate → Vai a Flymail</i>: è
            il tuo progetto. Lascia selezionate tutte le autorizzazioni.
          </p>
          <Button variant="ghost" size="sm" onClick={() => void api.accounts.cancelGoogle()}>
            Annulla
          </Button>
        </div>
      ) : (
        <>
          <div className="flex flex-col gap-1.5">
            <Label>Che cosa vuoi usare</Label>
            <ServicePicker value={services} onChange={setServices} />
            <span className="text-xs text-muted-foreground">
              Chiedo a Google solo i permessi che servono. Puoi cambiare idea dalle impostazioni.
            </span>
          </div>
          <ul className="flex flex-col gap-2 text-sm text-muted-foreground">
            {[
              "Si apre il browser sulla pagina di accesso di Google.",
              (target ?? from)
                ? `Entra con ${(target ?? from)!.email}.`
                : "Scegli l'account da collegare.",
              "Torna qui: comincio a scaricare subito.",
            ].map((t) => (
              <li key={t} className="flex gap-2">
                <Check className="mt-0.5 size-4 shrink-0 text-success" /> {t}
              </li>
            ))}
          </ul>
          {error && <p className="text-sm text-destructive">{error}</p>}
          <DialogFooter className="sm:justify-between">
            <Button variant="ghost" size="sm" onClick={onChangeClient}>
              Cambia client OAuth
            </Button>
            <Button onClick={() => void start()}>Accedi con Google</Button>
          </DialogFooter>
        </>
      )}
    </div>
  );
}

function AppearanceStep({ account, onDone }: { account: Account; onDone: () => void }) {
  const client = useQueryClient();
  const [label, setLabel] = useState(account.label);
  const [color, setColor] = useState<AccountColor>(account.color);
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true);
    try {
      await api.accounts.update(account.id, label, color, account.icon);
      refreshAccounts(client);
      toast.success(`${label.trim()} collegato`, {
        description: account.services.mail
          ? "Sto scaricando tutta la posta, a partire dai messaggi recenti."
          : "Sto scaricando calendari e contatti.",
      });
      onDone();
    } catch {
      toast.error("Il nome deve avere da 1 a 40 caratteri");
    } finally {
      setBusy(false);
    }
  };
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <p className="flex items-center gap-2 text-sm">
        <Check className="size-4 text-success" /> Collegato come <b>{account.email}</b>
      </p>
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="account-label">Nome</Label>
        <Input
          id="account-label"
          value={label}
          maxLength={40}
          onChange={(e) => setLabel(e.target.value)}
        />
      </div>
      <div className="flex flex-col gap-1.5">
        <Label>Colore</Label>
        <ColorPicker value={color} onChange={setColor} />
      </div>
      <DialogFooter>
        <Button type="submit" disabled={busy || !label.trim()}>
          Fine
        </Button>
      </DialogFooter>
    </form>
  );
}
