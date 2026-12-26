/** Settings → Dispositivi: the same settings, signatures and reminders on every device. */
import {
  Copy,
  KeyRound,
  Laptop,
  Loader2,
  Monitor,
  Power,
  QrCode as QrCodeIcon,
  RefreshCw,
  Smartphone,
  TriangleAlert,
  X,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useState } from "react";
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
import { useMailAccounts } from "@/features/mail/data";
import { useMail } from "@/features/mail/store";
import { Row } from "@/features/settings/row";
import type { DeviceStatus_Serialize, QrCode } from "@/lib/bindings";
import { accountColorCss, type AccountColor } from "@/lib/colors";
import { isPhone } from "@/lib/platform";
import { api } from "@/lib/tauri";

import { deviceErrorText, useAccountsElsewhere, useDevices, useRefreshDevices } from "./data";
import { ScanButton } from "./scan";

const PLATFORMS: Record<string, { icon: LucideIcon; label: string } | undefined> = {
  macos: { icon: Laptop, label: "Mac" },
  windows: { icon: Monitor, label: "Windows" },
  android: { icon: Smartphone, label: "Android" },
};

const when = new Intl.DateTimeFormat("it-IT", {
  day: "numeric",
  month: "short",
  hour: "2-digit",
  minute: "2-digit",
});

/** Runs one thing at a time, says how it went and reads the state again. */
function useWork() {
  const refresh = useRefreshDevices();
  const [busy, setBusy] = useState<string | null>(null);
  const run = async (id: string, work: () => Promise<unknown>, done?: string) => {
    setBusy(id);
    try {
      await work();
      if (done) toast.success(done);
      return true;
    } catch (e) {
      toast.error(deviceErrorText(e), { duration: 8000 });
      return false;
    } finally {
      await refresh();
      setBusy(null);
    }
  };
  return { busy, run };
}

export function DevicesSection() {
  const status = useDevices();
  if (!status) return null;
  return (
    <div className="flex flex-col gap-8">
      <p className="text-sm text-muted-foreground">
        Preferenze, firme, modelli, «Ricorda dopo», regole delle categorie e aspetto degli account:
        uguali su ogni dispositivo. Passano da una cartella di un tuo account, cifrati con un codice
        che conosci solo tu. Password ed email non ne fanno parte.
      </p>
      {status.account === null ? <Off /> : <On status={status} />}
    </div>
  );
}

function Off() {
  const { accounts } = useMailAccounts();
  const { busy, run } = useWork();
  const [picked, setPicked] = useState<number | null>(null);
  const [code, setCode] = useState("");
  const [found, setFound] = useState(false);
  const account = picked ?? accounts[0]?.id ?? null;

  const start = (id: number) =>
    run("start", () => api.devices.start(id), "Sincronizzazione attiva");
  const check = async (id: number) => {
    let used = false;
    if (await run("start", async () => void (used = await api.devices.inAccount(id)))) {
      if (used) setFound(true);
      else await start(id);
    }
  };

  return (
    <div>
      {isPhone && (
        <Row
          label="Collega al computer"
          hint="Sul computer apri Flymail, poi Impostazioni → Dispositivi → Collega il telefono."
        >
          <ScanButton />
        </Row>
      )}
      <Row
        label="Tieni uguali i tuoi dispositivi"
        hint="Scegli l'account in cui conservare i dati cifrati: meglio quello personale."
      >
        <div className="flex gap-2">
          <Select
            value={account === null ? "" : String(account)}
            onValueChange={(v) => setPicked(Number(v))}
          >
            <SelectTrigger className="w-40" aria-label="Account per i dati condivisi">
              <SelectValue placeholder="Nessun account" />
            </SelectTrigger>
            <SelectContent>
              {accounts.map((a) => (
                <SelectItem key={a.id} value={String(a.id)}>
                  {a.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <Button
            disabled={account === null || busy !== null}
            onClick={() => account !== null && void check(account)}
          >
            {busy === "start" && <Loader2 className="animate-spin" />} Attiva
          </Button>
        </div>
      </Row>
      <Row
        label="Ho già un codice"
        hint="Lo trovi in Flymail sull'altro dispositivo, qui in «Dispositivi». Prima collega qui l'account che conserva i dati."
      >
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void run("join", () => api.devices.join(code), "Dispositivo collegato");
          }}
        >
          <Input
            value={code}
            onChange={(e) => setCode(e.target.value.toUpperCase())}
            placeholder="XXXX-XXXX-…"
            aria-label="Codice dell'altro dispositivo"
            autoComplete="off"
            spellCheck={false}
            className="w-52 font-mono text-xs"
          />
          <Button type="submit" variant="outline" disabled={!code.trim() || busy !== null}>
            {busy === "join" && <Loader2 className="animate-spin" />} Collega
          </Button>
        </form>
      </Row>

      <AlertDialog open={found} onOpenChange={setFound}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Altri dispositivi usano già questo account</AlertDialogTitle>
            <AlertDialogDescription>
              Per unirti a loro annulla e scrivi il loro codice. Se invece ricominci da qui, quei
              dispositivi restano scollegati finché non inserisci il nuovo codice anche lì: nessuno
              perde ciò che ha già.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Annulla</AlertDialogCancel>
            <AlertDialogAction onClick={() => account !== null && void start(account)}>
              Ricomincia da qui
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

function On({ status }: { status: DeviceStatus_Serialize }) {
  const { accounts } = useMailAccounts();
  const { busy, run } = useWork();
  const [asking, setAsking] = useState<"renew" | "stop" | null>(null);
  const holder = accounts.find((a) => a.id === status.account);
  return (
    <>
      {status.problem && <Problem status={status} />}
      <div>
        <Row
          label="Dati condivisi"
          hint={
            status.last === null
              ? "Primo scambio in corso…"
              : `In ${holder?.label ?? "un account"}, aggiornati ${when.format(status.last)}`
          }
        >
          <Button
            size="sm"
            variant="outline"
            disabled={busy !== null}
            onClick={() => void run("now", api.devices.now)}
          >
            <RefreshCw className={busy === "now" ? "animate-spin" : undefined} /> Aggiorna ora
          </Button>
        </Row>
        <NameRow key={status.name} name={status.name} run={run} />
        <CodeRow />
      </div>

      <Others status={status} busy={busy} run={run} />
      <Elsewhere />

      <div>
        <Row
          label="Cambia il codice"
          hint="Se hai perso un dispositivo o qualcuno ha visto il codice. Gli altri dovranno inserire quello nuovo."
        >
          <Button
            size="sm"
            variant="outline"
            disabled={busy !== null}
            onClick={() => setAsking("renew")}
          >
            <KeyRound /> Cambia…
          </Button>
        </Row>
        <Row
          label="Disattiva la sincronizzazione"
          hint="Tutto resta su questo dispositivo così com'è."
        >
          <Button
            size="sm"
            variant="outline"
            disabled={busy !== null}
            onClick={() => setAsking("stop")}
          >
            <Power /> Disattiva…
          </Button>
        </Row>
      </div>

      <AlertDialog open={asking === "renew"} onOpenChange={(o) => !o && setAsking(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Cambiare il codice?</AlertDialogTitle>
            <AlertDialogDescription>
              Gli altri dispositivi smettono di ricevere novità finché non inserisci lì il nuovo
              codice. Ciò che hanno già resta dov'è: se un dispositivo è rubato, revoca anche il suo
              accesso ai tuoi account.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Annulla</AlertDialogCancel>
            <AlertDialogAction
              onClick={() => void run("renew", api.devices.renew, "Il codice è cambiato")}
            >
              Cambia il codice
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog open={asking === "stop"} onOpenChange={(o) => !o && setAsking(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Disattivare la sincronizzazione?</AlertDialogTitle>
            <AlertDialogDescription>
              Puoi scollegare solo questo dispositivo, oppure eliminare anche i dati condivisi
              dall'account. In entrambi i casi nessun dispositivo perde ciò che ha già.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Annulla</AlertDialogCancel>
            <AlertDialogAction
              variant="outline"
              onClick={() => void run("stop", () => api.devices.stop(true), "Dati eliminati")}
            >
              Elimina i dati condivisi
            </AlertDialogAction>
            <AlertDialogAction
              onClick={() =>
                void run("stop", () => api.devices.stop(false), "Dispositivo scollegato")
              }
            >
              Solo qui
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}

type Run = ReturnType<typeof useWork>["run"];

function Problem({ status }: { status: DeviceStatus_Serialize }) {
  const { busy, run } = useWork();
  const [code, setCode] = useState("");
  const text = {
    codeChanged: "Il codice è cambiato su un altro dispositivo: scrivi quello nuovo.",
    accountUnavailable:
      "L'account che conserva i dati non è collegato, o non ha la posta attiva: sistemalo in «Account».",
    keyMissing:
      "Il codice non è più nel portachiavi: scrivilo di nuovo, oppure disattiva e riattiva.",
    failed: status.detail ?? "Lo scambio non è riuscito: riprovo tra poco.",
  }[status.problem!];
  const needsCode = status.problem === "codeChanged" || status.problem === "keyMissing";
  return (
    <div className="flex flex-col gap-3 rounded-xl border border-warning/40 bg-warning/10 p-4 text-sm">
      <p className="flex gap-2.5">
        <TriangleAlert className="mt-0.5 size-4 shrink-0 text-warning" /> {text}
      </p>
      {needsCode && (
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void run("join", () => api.devices.join(code), "Dispositivo collegato");
          }}
        >
          <Input
            value={code}
            onChange={(e) => setCode(e.target.value.toUpperCase())}
            placeholder="XXXX-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX"
            aria-label="Nuovo codice"
            autoComplete="off"
            spellCheck={false}
            className="bg-background font-mono text-xs"
          />
          <Button type="submit" disabled={!code.trim() || busy !== null}>
            {busy && <Loader2 className="animate-spin" />} Collega
          </Button>
        </form>
      )}
    </div>
  );
}

function NameRow({ name, run }: { name: string; run: Run }) {
  const [value, setValue] = useState(name);
  const save = () => {
    const next = value.trim();
    if (next && next !== name) void run("name", () => api.devices.rename(next));
    else setValue(name);
  };
  return (
    <Row label="Nome di questo dispositivo" hint="Come lo vedi sugli altri." htmlFor="device-name">
      <Input
        id="device-name"
        className="w-56"
        maxLength={60}
        value={value}
        onChange={(e) => setValue(e.target.value)}
        onBlur={save}
        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
      />
    </Row>
  );
}

/** What the camera of a phone reads. It is a key too, and goes away by itself. */
const SHOWN_MS = 3 * 60_000;

function PhoneRow() {
  const [qr, setQr] = useState<QrCode | null>(null);
  useEffect(() => {
    if (!qr) return;
    const timer = setTimeout(() => setQr(null), SHOWN_MS);
    return () => clearTimeout(timer);
  }, [qr]);
  const show = async () => {
    try {
      setQr(await api.devices.pairingCode());
    } catch (e) {
      toast.error(deviceErrorText(e));
    }
  };
  return (
    <>
      <Row
        label="Collega il telefono"
        hint="Apri Flymail sul telefono, tocca «Inquadra il codice» e punta la fotocamera qui."
      >
        <Button
          size="sm"
          variant={qr ? "outline" : "default"}
          onClick={() => (qr ? setQr(null) : void show())}
        >
          <QrCodeIcon /> {qr ? "Nascondi" : "Mostra il codice QR"}
        </Button>
      </Row>
      {qr && (
        <div className="flex items-center gap-5 border-b py-4">
          <svg
            role="img"
            aria-label="Codice QR per il telefono"
            // The empty border is part of the code. Black on white in any theme, for the camera.
            viewBox={`-3 -3 ${qr.size + 6} ${qr.size + 6}`}
            shapeRendering="crispEdges"
            className="size-64 shrink-0 rounded-xl border bg-white"
          >
            <path d={qr.path} fill="#000" />
          </svg>
          <p className="text-xs leading-5 text-muted-foreground">
            Il telefono riceve il codice di sincronizzazione, il tuo progetto Google e il token
            degli aggiornamenti. Nessuna password: lì ti chiederà solo di accedere all'account.
            <br />
            <br />
            Non fotografarlo e non condividerlo. Sparisce da solo dopo tre minuti.
          </p>
        </div>
      )}
    </>
  );
}

/** The code is a key: it shows up only when asked for. */
function CodeRow() {
  const [code, setCode] = useState<string | null>(null);
  const show = async () => {
    try {
      setCode(await api.devices.code());
    } catch (e) {
      toast.error(deviceErrorText(e));
    }
  };
  const copy = async () => {
    await navigator.clipboard.writeText(code!);
    toast.success("Codice copiato");
  };
  return (
    <>
      {!isPhone && <PhoneRow />}
      <Row
        label="Collega un altro dispositivo"
        hint="Lì collega questo stesso account, poi apri Impostazioni → Dispositivi e scrivi il codice."
      >
        <Button
          size="sm"
          variant="outline"
          onClick={() => (code === null ? void show() : setCode(null))}
        >
          <KeyRound /> {code === null ? "Mostra il codice" : "Nascondi"}
        </Button>
      </Row>
      {code !== null && (
        <div className="flex flex-col gap-2 border-b py-4">
          <div className="flex items-center gap-2">
            <code className="flex-1 rounded-lg bg-muted px-3 py-2.5 text-center font-mono text-sm tracking-wide select-all">
              {code}
            </code>
            <Button
              size="icon"
              variant="ghost"
              aria-label="Copia il codice"
              onClick={() => void copy()}
            >
              <Copy />
            </Button>
          </div>
          <p className="text-xs text-muted-foreground">
            Conservalo in un posto sicuro, come un gestore di password: chi ha il codice e l'accesso
            all'account può leggere questi dati.
          </p>
        </div>
      )}
    </>
  );
}

function Others({
  status,
  busy,
  run,
}: {
  status: DeviceStatus_Serialize;
  busy: string | null;
  run: Run;
}) {
  return (
    <div>
      <h3 className="mb-1 text-sm font-medium">Altri dispositivi</h3>
      {status.others.length === 0 && (
        <p className="py-2 text-sm text-muted-foreground">Nessuno, per ora.</p>
      )}
      {status.others.map((d) => {
        const { icon: Icon, label } = PLATFORMS[d.platform] ?? { icon: Monitor, label: "Computer" };
        return (
          <div key={d.id} className="flex items-center gap-3 border-b py-3 last:border-b-0">
            <Icon className="size-5 text-muted-foreground" strokeWidth={1.75} />
            <div className="min-w-0 flex-1">
              <p className="truncate text-sm font-medium">{d.name}</p>
              <p className="text-xs text-muted-foreground">
                {label}, ultima modifica condivisa {when.format(d.at)}
              </p>
            </div>
            <Button
              size="icon"
              variant="ghost"
              disabled={busy !== null}
              aria-label={`Togli ${d.name} dall'elenco`}
              title="Togli dall'elenco un dispositivo che non usi più"
              onClick={() => void run("dismiss", () => api.devices.dismiss(d.id))}
            >
              {busy === "dismiss" ? <Loader2 className="animate-spin" /> : <X />}
            </Button>
          </div>
        );
      })}
    </div>
  );
}

/** Accounts of the other devices: here only the sign-in is missing. */
function Elsewhere() {
  const accounts = useAccountsElsewhere();
  const refresh = useRefreshDevices();
  const openWizard = useMail((s) => s.openWizard);
  if (accounts.length === 0) return null;
  return (
    <div>
      <h3 className="mb-1 text-sm font-medium">Account degli altri dispositivi</h3>
      <p className="mb-1 text-xs text-muted-foreground">
        Nome, colore e server sono già pronti: manca solo l'accesso, che resta su ogni dispositivo.
      </p>
      {accounts.map((a) => (
        <div key={a.key} className="flex items-center gap-3 border-b py-3 last:border-b-0">
          <span
            className="size-3 shrink-0 rounded-full"
            style={{ background: accountColorCss(a.color as AccountColor) }}
          />
          <div className="min-w-0 flex-1">
            <p className="truncate text-sm font-medium">{a.label}</p>
            <p className="truncate text-xs text-muted-foreground">{a.email}</p>
          </div>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => void api.devices.hide(a.key).then(refresh)}
          >
            Non qui
          </Button>
          <Button size="sm" variant="outline" onClick={() => openWizard(undefined, a)}>
            Collega
          </Button>
        </div>
      ))}
    </div>
  );
}
