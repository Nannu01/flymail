/** Settings → AI: whether it helps, what it may do alone, how it looks (docs/UI_SPEC.md §15). */
import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
  CalendarHeart,
  CircleCheck,
  CircleX,
  ExternalLink,
  Loader2,
  PlugZap,
  TriangleAlert,
  type LucideIcon,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { AUTONOMY } from "@/features/ai/autonomy";
import { aiError, useAi } from "@/features/ai/data";
import { GROUPS, KINDS } from "@/features/ai/found-data";
import { KindBadge } from "@/features/ai/kind-badge";
import { AiButton, AiIcon } from "@/features/ai/spark";
import { isPhone } from "@/lib/platform";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import { api, openExternal } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { ArchiveReading } from "./ai-archive";
import { ClaudeChoice, NanoChoice } from "./ai-model";
import { ForThePhone, FromTheComputer } from "./ai-relay";
import { Row } from "./row";
import { hiddenHere } from "./settings-index";
import { Toggle } from "./toggle";

export function AiSection() {
  const { ai } = useSettings();
  const { setAi } = useUpdateSettings();
  const { status } = useAi();
  const nano = status?.engine === "nano";
  const none = nano && status.state === "missing";
  return (
    <div className="flex flex-col gap-7">
      <div className="ai-box flex items-center gap-4 rounded-2xl px-4 py-3.5">
        <span className="ai-fill ai-shine flex size-11 shrink-0 items-center justify-center rounded-2xl shadow-[0_8px_22px_-8px_var(--ai-a)]">
          <svg viewBox="0 0 24 24" fill="currentColor" className="size-6" aria-hidden>
            <path d="M11 3.2c.3-1 1.7-1 2 0l1.5 4.9a2 2 0 0 0 1.4 1.4l4.9 1.5c1 .3 1 1.7 0 2l-4.9 1.5a2 2 0 0 0-1.4 1.4L13 20.8c-.3 1-1.7 1-2 0l-1.5-4.9a2 2 0 0 0-1.4-1.4L3.2 13c-1-.3-1-1.7 0-2l4.9-1.5a2 2 0 0 0 1.4-1.4z" />
          </svg>
        </span>
        <p className="min-w-0 text-sm text-muted-foreground">
          {none
            ? "Questo telefono non ha un'AI integrata che Flymail possa usare. Può usare quella del tuo computer: segui i passi qui sotto."
            : nano
              ? "Riassume, traduce, scrive ed esegue i tuoi comandi con Gemini Nano, l'AI dentro il telefono: i testi non escono da qui."
              : isPhone
                ? "Riassume, traduce, scrive ed esegue i tuoi comandi con Claude, attraverso il tuo computer."
                : "Riassume, traduce, scrive ed esegue i tuoi comandi con Claude Code, il programma di Anthropic, e il tuo account Claude."}
        </p>
      </div>

      <div>
        <Toggle
          label="Aiuto dell'AI"
          hint="I pulsanti nei messaggi, nella composizione, nella Home e tra i comandi."
          checked={ai.buttons}
          onChange={(buttons) => setAi({ buttons })}
        />
        <Toggle
          label="Invia i testi a Claude"
          hint="Email, eventi e contatti che servono alla risposta vanno ad Anthropic e contano nei limiti del tuo piano. Senza, l'AI non risponde."
          checked={ai.claude}
          onChange={(claude) => setAi({ claude })}
        />
        {!isPhone && <Check />}
      </div>

      {isPhone ? <FromTheComputer check={<Check />} /> : <ForThePhone />}
      {(!none || isPhone) && <FromMail />}
      {status && !none && (nano ? <NanoChoice /> : <ClaudeChoice />)}

      <Cards
        label="Autonomia dei comandi"
        hint="Che cosa può fare da sola quando le chiedi qualcosa. Si cambia anche ogni volta, nel pannello."
        value={ai.autonomy}
        options={AUTONOMY}
        onChange={(autonomy) => setAi({ autonomy })}
      />
    </div>
  );
}

/** What the AI reads by itself, and what it does with it. */
function FromMail() {
  const { ai } = useSettings();
  const { setAi } = useUpdateSettings();
  // Claude reads nothing without the consent above.
  const asleep = !ai.buttons
    ? "Prima attiva «Aiuto dell'AI»."
    : !isPhone && !ai.claude
      ? "Prima attiva «Invia i testi a Claude»: senza, l'AI non può leggere le mail."
      : null;
  return (
    <section
      aria-label="Dalle mail al calendario"
      className="ai-box flex flex-col rounded-2xl px-4 pt-4 pb-1"
    >
      <div className="flex items-start gap-3">
        <AiIcon icon={CalendarHeart} className="mt-0.5 size-5.5" />
        <div className="min-w-0">
          <h3 className="text-sm font-semibold">Dalle mail al calendario</h3>
          <p className="mt-0.5 text-xs text-muted-foreground">
            L'AI legge i messaggi appena arrivano, prima che tu li apra, e una volta quelli che
            c'erano già. Riconosce cose da fare, scadenze, conti da pagare, pagamenti, pacchi,
            viaggi, prenotazioni, visite ed esami. Se sbaglia tipo lo cambi dalla card, e se ne
            ricorda. Le card sono le stesse su tutti i dispositivi collegati.
          </p>
        </div>
      </div>
      <ul
        aria-label="Che cosa riconosce"
        className="mt-3 mb-1 grid grid-cols-3 gap-1.5 phone:grid-cols-1"
      >
        {GROUPS.map((g) => (
          <li
            key={g.id}
            className="flex min-w-0 items-start gap-2 rounded-xl border bg-island/70 p-2 text-xs"
          >
            <KindBadge look={g} />
            <span className="min-w-0">
              <span className="block font-medium">{g.label}</span>
              <span className="block text-2xs text-muted-foreground">
                {g.kinds.map((k) => KINDS[k].many.toLowerCase()).join(", ")}
              </span>
            </span>
          </li>
        ))}
      </ul>
      <Toggle
        label="Leggi le mail e prepara le card"
        hint={
          isPhone
            ? "Il telefono lavora solo mentre Flymail è aperto: Android non lo permette alle app in sfondo."
            : "Compaiono già pronte sopra il messaggio, e si cercano per tipo. Passano dall'AI solo le mail che sembrano contenere qualcosa."
        }
        checked={ai.events !== "ask"}
        onChange={(on) => setAi({ events: on ? "suggest" : "ask" })}
      />
      <Toggle
        label="Aggiungili da sola al calendario"
        hint="Solo ciò che ha una data, senza chiedertelo e con un avviso ogni volta. Puoi sempre toglierli."
        checked={ai.events === "add"}
        onChange={(on) => setAi({ events: on ? "add" : "suggest" })}
      />
      <ArchiveReading />
      {asleep && ai.events !== "ask" && (
        <p role="status" className="flex items-center gap-2 pb-3 text-xs text-warning-text">
          <TriangleAlert className="size-4 shrink-0" /> {asleep}
        </p>
      )}
    </section>
  );
}

/** One of three ways to behave, each with its icon. */
function Cards<T extends string>({
  label,
  hint,
  value,
  options,
  onChange,
}: {
  label: string;
  hint: string;
  value: T;
  options: { id: T; label: string; hint: string; icon: LucideIcon }[];
  onChange: (v: T) => void;
}) {
  return (
    <div data-setting={label}>
      <h3 className="text-sm font-medium">{label}</h3>
      <p className="mt-0.5 mb-3 text-xs text-muted-foreground">{hint}</p>
      <div role="radiogroup" aria-label={label} className="grid gap-2 sm:grid-cols-3">
        {options.map((o) => (
          <button
            key={o.id}
            type="button"
            role="radio"
            aria-checked={o.id === value}
            onClick={() => onChange(o.id)}
            className={cn(
              "flex flex-col gap-1.5 rounded-2xl border p-3.5 text-left transition-[scale,background-color] outline-none hover:bg-hover focus-visible:ring-[3px] focus-visible:ring-ai/40 active:scale-[0.98] phone:flex-row phone:gap-3",
              o.id === value && "ai-box",
            )}
          >
            <AiIcon icon={o.icon} className="size-5.5" />
            <span className="min-w-0">
              <span className="block text-sm font-medium">{o.label}</span>
              <span className="mt-0.5 block text-xs text-muted-foreground">{o.hint}</span>
            </span>
          </button>
        ))}
      </div>
    </div>
  );
}

/** A question from beginning to end: what the program really answers. */
function Check() {
  const client = useQueryClient();
  const { status } = useAi();
  const engine = status?.engine ?? "claude";
  const check = useMutation({
    mutationFn: api.ai.check,
    onSettled: () => void client.invalidateQueries({ queryKey: ["ai", "status"] }),
  });
  const r = check.data;
  const label = "Prova il collegamento";
  if (hiddenHere(label)) return null;
  return (
    <div>
      <Row label={label} hint="Fa una domanda vera e ti dice com'è andata.">
        <AiButton
          size="sm"
          busy={check.isPending}
          disabled={check.isPending}
          onClick={() => check.mutate()}
        >
          {check.isPending ? <Loader2 className="animate-spin" /> : <PlugZap />} Prova
        </AiButton>
      </Row>
      {(r || check.isError) && (
        <div
          role="status"
          className={cn(
            "mt-1 flex gap-3 rounded-2xl border p-3.5 text-sm",
            r?.answers
              ? "border-success/40 bg-success/8"
              : "border-destructive/40 bg-destructive/6",
          )}
        >
          {r?.answers ? (
            <CircleCheck className="size-5 shrink-0 text-success" />
          ) : (
            <CircleX className="size-5 shrink-0 text-destructive" />
          )}
          <div className="flex min-w-0 flex-col gap-1.5">
            <p className="font-medium">
              {r?.answers
                ? `Funziona: ha risposto in ${r.seconds.toLocaleString("it-IT", { maximumFractionDigits: 1 })} secondi`
                : aiError(r ? { kind: r.problem, message: r.detail } : check.error, engine)}
            </p>
            {r?.answers && r.model && (
              <p className="text-xs text-muted-foreground select-text">Modello: {r.model}</p>
            )}
            {r?.program && (
              <p className="text-xs break-all text-muted-foreground select-text">
                Claude Code {r.version ?? "(versione sconosciuta)"}, in {r.program}
              </p>
            )}
            {r && !r.answers && r.detail && (
              <p className="rounded-lg bg-hover px-2.5 py-1.5 font-mono text-xs break-words select-text">
                {r.detail}
              </p>
            )}
            {!r?.answers && r?.problem === "clientMissing" && (
              <Button
                size="xs"
                variant="outline"
                className="self-start"
                onClick={() => openExternal("https://code.claude.com/docs/en/setup")}
              >
                <ExternalLink /> Come si installa
              </Button>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
