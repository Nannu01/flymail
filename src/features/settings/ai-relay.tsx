/** Claude for the phone, through the computer that is on (docs/UI_SPEC.md §15). */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Check,
  Laptop,
  MonitorSmartphone,
  PlugZap,
  Smartphone,
  TriangleAlert,
  type LucideIcon,
} from "lucide-react";
import { useEffect } from "react";

import { Button } from "@/components/ui/button";
import { AiIcon } from "@/features/ai/spark";
import { useDevices } from "@/features/devices/data";
import { ScanButton } from "@/features/devices/scan";
import { useMail } from "@/features/mail/store";
import type { AiComputer_Serialize } from "@/lib/bindings";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { Toggle } from "./toggle";

const openDevices = () => useMail.getState().setSettingsOpen(true, "devices");

/** On a computer: it answers the phone too. */
export function ForThePhone() {
  const { ai } = useSettings();
  const { setAi } = useUpdateSettings();
  const devices = useDevices();
  const problem = !ai.relay
    ? null
    : devices && devices.account === null
      ? "devices"
      : !ai.claude || !ai.buttons
        ? "claude"
        : null;
  return (
    <section
      aria-label="Per il telefono"
      className="ai-box flex flex-col rounded-2xl px-4 pt-4 pb-1"
    >
      <Head icon={MonitorSmartphone} title="Claude anche sul telefono">
        Il telefono chiede, questo computer risponde con il tuo Claude Code: senza chiavi API. Le
        domande passano cifrate dalla cartella dei dispositivi collegati.
      </Head>
      <Toggle
        label="Rispondi al telefono"
        hint="Finché Flymail è aperta, anche con la finestra chiusa. Il computer resta sveglio se è collegato alla corrente; con il coperchio chiuso di solito dorme lo stesso."
        checked={ai.relay}
        onChange={(relay) => setAi({ relay })}
      />
      {problem && (
        <div role="status" className="flex items-center gap-2 pb-3 text-xs text-warning-text">
          <TriangleAlert className="size-4 shrink-0" />
          <span className="mr-auto">
            {problem === "devices"
              ? "Prima collega il telefono a questo computer."
              : "Prima attiva «Aiuto dell'AI» e «Invia i testi a Claude»."}
          </span>
          {problem === "devices" && (
            <Button size="xs" variant="outline" onClick={openDevices}>
              Collega
            </Button>
          )}
        </div>
      )}
      {ai.relay && !problem && (
        <p className="flex items-center gap-2 pb-3 text-xs text-muted-foreground">
          <Check className="size-4 shrink-0 text-success" /> Pronto. Sul telefono apri Impostazioni
          → AI e segui i passi.
        </p>
      )}
    </section>
  );
}

/** What the phone knows of the computers. While something is missing it looks again. */
function useComputers(waiting: boolean) {
  return (
    useQuery({
      queryKey: ["ai", "computers"],
      queryFn: async () => {
        // The computer says it is ready through the shared folder.
        if (waiting) await api.devices.now().catch(() => {});
        return api.ai.computers();
      },
      refetchInterval: waiting ? 6000 : 60_000,
    }).data ?? []
  );
}

/** On a phone: the steps to use the Claude of the computer, each ticked by itself. */
export function FromTheComputer({ check }: { check: React.ReactNode }) {
  const { ai } = useSettings();
  const { setAi } = useUpdateSettings();
  const client = useQueryClient();
  const devices = useDevices();
  const synced = devices !== undefined && devices.account !== null;
  const computers = useComputers(true);
  const ready = computers.find((c) => c.ready);
  const linked = synced && computers.length > 0;
  const on = ai.relay && ai.claude;
  // Who answers is another now.
  const helper = ready?.id;
  useEffect(() => {
    void client.invalidateQueries({ queryKey: ["ai", "status"] });
  }, [client, helper, on]);
  const steps = [linked, Boolean(ready), on];
  const next = steps.indexOf(false);
  const at = (n: number) => ({ n: n + 1, done: steps[n]!, now: next === n });
  return (
    <section
      aria-label="Claude dal computer"
      data-setting="Usa il Claude del computer"
      className="ai-box flex flex-col gap-4 rounded-2xl p-4"
    >
      <Head icon={MonitorSmartphone} title="Usa il Claude del computer">
        Riassunti, testi e comandi con il tuo Claude Code, senza chiavi API: risponde il computer,
        finché resta acceso con Flymail aperta. Ogni risposta arriva in qualche secondo e conta nei
        limiti del tuo piano.
      </Head>
      <ol className="flex flex-col gap-4">
        <Step {...at(0)} title="Collega il computer">
          {linked ? (
            <Names all={computers} />
          ) : synced ? (
            "I dispositivi sono attivi, ma non vedo ancora un computer: aprici Flymail e collegalo con lo stesso codice."
          ) : (
            <>
              Sul computer apri Impostazioni → Dispositivi collegati, attiva «Tieni uguali i tuoi
              dispositivi» e premi «Mostra il codice QR». Poi inquadralo da qui.
              <span className="mt-2.5 flex flex-wrap gap-2">
                <ScanButton />
                <Button size="sm" variant="outline" onClick={openDevices}>
                  Ho un codice
                </Button>
              </span>
            </>
          )}
        </Step>
        <Step {...at(1)} title="Accendi l'opzione sul computer">
          {ready ? (
            `«${ready.name}» è pronto a rispondere.`
          ) : (
            <>
              Con Flymail 0.13.3 o più recente e Claude Code installato, sul computer apri
              Impostazioni → AI, attiva «Invia i testi a Claude» e poi «Rispondi al telefono».
              Questo passo si spunta da solo entro un minuto.
              {computers.some((c) => c.ready === false) && (
                <span className="mt-1.5 flex gap-1.5 text-warning-text">
                  <TriangleAlert className="mt-px size-3.5 shrink-0" /> L'opzione è accesa, ma lì
                  manca «Aiuto dell'AI» o «Invia i testi a Claude».
                </span>
              )}
            </>
          )}
        </Step>
        <Step {...at(2)} title="Usalo da questo telefono">
          <div className="text-foreground">
            <Toggle
              label="Chiedi al computer"
              hint="I testi che servono alla risposta passano cifrati dal tuo account al computer, e da lì vanno ad Anthropic."
              checked={on}
              disabled={!linked && !on}
              onChange={(relay) => setAi(relay ? { relay, claude: true } : { relay })}
            />
          </div>
        </Step>
      </ol>
      {on && ready && check}
      {on && (
        <p className="flex gap-2 text-xs text-muted-foreground">
          <PlugZap className="mt-px size-3.5 shrink-0" /> Se il computer è spento o dorme, il
          telefono usa la sua AI quando ce l'ha; altrimenti te lo dice.
        </p>
      )}
    </section>
  );
}

function Head({
  icon,
  title,
  children,
}: {
  icon: LucideIcon;
  title: string;
  children: React.ReactNode;
}) {
  return (
    <div className="flex items-start gap-3">
      <AiIcon icon={icon} className="mt-0.5 size-5.5" />
      <div className="min-w-0">
        <h3 className="text-sm font-semibold">{title}</h3>
        <p className="mt-0.5 text-xs text-muted-foreground">{children}</p>
      </div>
    </div>
  );
}

function Step({
  n,
  done,
  now,
  title,
  children,
}: {
  n: number;
  done: boolean;
  now: boolean;
  title: string;
  children: React.ReactNode;
}) {
  return (
    <li className="flex gap-3" aria-current={now ? "step" : undefined}>
      <span
        role="img"
        aria-label={done ? `Passo ${n}, fatto` : `Passo ${n}`}
        className={cn(
          "flex size-6 shrink-0 items-center justify-center rounded-full text-xs font-semibold tabular",
          done
            ? "bg-success/15 text-success"
            : now
              ? "ai-fill text-white"
              : "border text-muted-foreground",
        )}
      >
        {done ? <Check className="size-3.5" strokeWidth={3} /> : n}
      </span>
      <div className="min-w-0 flex-1">
        <h4 className={cn("text-sm font-medium", !done && !now && "text-muted-foreground")}>
          {title}
        </h4>
        <div className="mt-0.5 text-xs text-muted-foreground">{children}</div>
      </div>
    </li>
  );
}

function Names({ all }: { all: AiComputer_Serialize[] }) {
  return (
    <span className="flex flex-wrap gap-x-3 gap-y-1">
      {all.map((c) => (
        <span key={c.id} className="flex items-center gap-1.5">
          {c.platform === "android" ? (
            <Smartphone className="size-3.5" />
          ) : (
            <Laptop className="size-3.5" />
          )}
          {c.name}
        </span>
      ))}
    </span>
  );
}
