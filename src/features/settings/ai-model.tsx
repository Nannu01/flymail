/** Which AI answers, how much it thinks, and what that costs (docs/UI_SPEC.md §15). */
import { useQuery } from "@tanstack/react-query";
import {
  BookOpenText,
  Check,
  Crown,
  Feather,
  Gauge,
  Info,
  Leaf,
  Rabbit,
  Sparkles,
  Telescope,
  TriangleAlert,
  WandSparkles,
  type LucideIcon,
} from "lucide-react";
import { useState } from "react";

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
import { AiIcon } from "@/features/ai/spark";
import type { ClaudeModel, Effort, NanoModel } from "@/lib/bindings";
import { isPhone } from "@/lib/platform";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { Choice } from "./choice";
import { Row } from "./row";

type Option<T> = {
  id: T;
  label: string;
  hint: string;
  icon: LucideIcon;
  /** From 1 to 4: how fast it eats the limits of the plan. */
  weight?: number;
};

const MODELS: Option<ClaudeModel>[] = [
  {
    id: "auto",
    label: "Automatico",
    hint: "Haiku per le cose brevi, Sonnet per scrivere e per i comandi.",
    icon: WandSparkles,
  },
  { id: "haiku", label: "Haiku", hint: "Il più veloce.", icon: Rabbit, weight: 1 },
  { id: "sonnet", label: "Sonnet", hint: "Equilibrato.", icon: Feather, weight: 2 },
  { id: "opus", label: "Opus", hint: "Per i compiti difficili.", icon: Telescope, weight: 3 },
  { id: "fable", label: "Fable", hint: "Il più capace.", icon: Crown, weight: 4 },
];

const EFFORTS: { value: Effort; label: string }[] = [
  { value: "auto", label: "Automatico" },
  { value: "low", label: "Basso" },
  { value: "medium", label: "Medio" },
  { value: "high", label: "Alto" },
  { value: "xhigh", label: "Molto alto" },
  { value: "max", label: "Massimo" },
];

const READERS: { value: ClaudeModel; label: string }[] = [
  { value: "auto", label: "Automatico" },
  { value: "haiku", label: "Haiku" },
  { value: "sonnet", label: "Sonnet" },
  { value: "opus", label: "Opus" },
];

const VARIANTS: Record<NanoModel, Omit<Option<NanoModel>, "id">> = {
  auto: { label: "Automatico", hint: "Quello che il telefono consiglia.", icon: WandSparkles },
  fast: { label: "Veloce", hint: "Risponde prima.", icon: Rabbit },
  full: { label: "Completo", hint: "Più preciso, più lento.", icon: Telescope },
  preview: { label: "Anteprima", hint: "La prossima versione, in prova.", icon: Sparkles },
};

export function ClaudeChoice() {
  const { ai } = useSettings();
  const { setAi } = useUpdateSettings();
  const [asking, setAsking] = useState(false);
  return (
    <section aria-label="Modello" className="flex flex-col gap-3" data-setting="Modello di Claude">
      <div>
        <h3 className="text-sm font-medium">Modello di Claude</h3>
        <p className="mt-0.5 text-xs text-muted-foreground">
          Per riassunti, testi, ricerche e comandi. Vale solo su questo{" "}
          {isPhone ? "telefono" : "computer"}.
        </p>
      </div>
      <Tiles
        label="Modello di Claude"
        options={MODELS}
        value={ai.model}
        onChange={(model) => (model === "fable" ? setAsking(true) : setAi({ model }))}
      />
      <div>
        <Row
          label="Impegno"
          hint="Quanto ragiona prima di rispondere. Più impegno: risposte più lente e più consumo."
        >
          <Choice
            label="Impegno"
            value={ai.effort}
            options={EFFORTS}
            onChange={(effort) => setAi({ effort })}
          />
        </Row>
        <Row
          label="Modello per leggere le mail in arrivo"
          hint="Lavora da solo sui messaggi che sembrano contenere qualcosa. Automatico usa Sonnet con poco impegno; Haiku consuma meno ma sbaglia più spesso."
        >
          <Choice
            label="Modello per leggere le mail in arrivo"
            value={ai.reader}
            options={READERS}
            onChange={(reader) => setAi({ reader })}
          />
        </Row>
      </div>
      <Usage />
      <AlertDialog open={asking} onOpenChange={setAsking}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Usare Fable?</AlertDialogTitle>
            <AlertDialogDescription>
              È il modello che consuma di più. Con i piani Pro e Team standard non è compreso: usa i
              crediti a pagamento, se li hai attivati, e Claude Code non chiede conferma ogni volta.
              Con Max e Ultra è compreso, fino a metà del limite settimanale.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Annulla</AlertDialogCancel>
            <AlertDialogAction onClick={() => setAi({ model: "fable" })}>
              Usa Fable
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  );
}

/** The models inside this phone: the system says which ones there are. */
export function NanoChoice() {
  const { ai } = useSettings();
  const { setAi } = useUpdateSettings();
  const { data } = useQuery({ queryKey: ["ai", "models"], queryFn: api.ai.phoneModels });
  if (!data) return null;
  const options = data
    .filter((m) => m.id === "auto" || m.state !== "missing")
    .map((m) => {
      const v = VARIANTS[m.id];
      const later = m.state === "downloadable" ? " Va scaricato." : "";
      return { ...v, id: m.id, hint: `${v.hint}${later}${m.name ? ` (${m.name})` : ""}` };
    });
  return (
    <section
      aria-label="Modello"
      className="flex flex-col gap-3"
      data-setting="Modello di Gemini Nano"
    >
      <div>
        <h3 className="text-sm font-medium">Modello di Gemini Nano</h3>
        <p className="mt-0.5 text-xs text-muted-foreground">
          {options.length > 1
            ? "Vale solo su questo telefono."
            : "Questo telefono ne offre uno solo."}{" "}
          Lavora dentro il telefono: non consuma nulla del tuo account Claude.
        </p>
      </div>
      <Tiles
        label="Modello di Gemini Nano"
        options={options}
        value={options.some((o) => o.id === ai.nano) ? ai.nano : "auto"}
        onChange={(nano) => setAi({ nano })}
      />
    </section>
  );
}

function Tiles<T extends string>({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: Option<T>[];
  value: T;
  onChange: (v: T) => void;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="grid grid-cols-2 gap-2 phone:grid-cols-1">
      {options.map((o) => (
        <button
          key={o.id}
          type="button"
          role="radio"
          aria-checked={o.id === value}
          onClick={() => onChange(o.id)}
          className={cn(
            "flex items-center gap-3 rounded-2xl border px-3.5 py-2.5 text-left transition-[scale,background-color] outline-none hover:bg-hover focus-visible:ring-[3px] focus-visible:ring-ai/40 active:scale-[0.98]",
            o.id === "auto" && "col-span-full",
            o.id === value && "ai-box",
          )}
        >
          <AiIcon icon={o.icon} className="size-5.5" />
          <span className="min-w-0 flex-1">
            <span className="flex items-center gap-2 text-sm font-medium">
              {o.label}
              {o.weight && <Weight of={o.weight} />}
            </span>
            <span className="block text-xs text-muted-foreground">{o.hint}</span>
          </span>
          {o.id === value && <Check className="size-4 shrink-0 text-ai" strokeWidth={2.6} />}
        </button>
      ))}
    </div>
  );
}

const WORDS = ["", "minimo", "medio", "alto", "molto alto"];

function Weight({ of }: { of: number }) {
  return (
    <span
      role="img"
      aria-label={`Consumo ${WORDS[of]}`}
      title={`Consumo ${WORDS[of]}`}
      className="flex items-end gap-0.5"
    >
      {[1, 2, 3, 4].map((i) => (
        <span
          key={i}
          style={{ height: 3 + i * 2 }}
          className={cn("w-1 rounded-full", i <= of ? "bg-ai" : "bg-border")}
        />
      ))}
    </span>
  );
}

const FACTS: { icon: LucideIcon; text: string }[] = [
  {
    icon: Gauge,
    text: "Flymail usa il tuo piano Claude: ogni risposta conta negli stessi limiti di claude.ai e Claude Code, quello della sessione di 5 ore e quello settimanale.",
  },
  {
    icon: BookOpenText,
    text: "Pesano la lunghezza dei testi letti, il modello e l'impegno. Un comando che cerca tra molte mail consuma più di un riassunto.",
  },
  {
    icon: Leaf,
    text: "Ogni mail passa dall'AI una volta sola, su un solo dispositivo, e solo se sembra contenere qualcosa. Quelle vecchie vanno otto alla volta. Finiti i limiti, l'AI si ferma fino al rinnovo.",
  },
  {
    icon: TriangleAlert,
    text: "Se sul computer c'è una chiave ANTHROPIC_API_KEY, Claude Code può usare quella: si paga a consumo, fuori dal piano.",
  },
];

function Usage() {
  return (
    <div className="rounded-2xl border bg-canvas/50 p-4">
      <h4 className="flex items-center gap-2 text-sm font-medium">
        <Info className="size-4 text-ai" /> Come conta nel tuo account
      </h4>
      <ul className="mt-2.5 flex flex-col gap-2">
        {FACTS.map(({ icon: Icon, text }) => (
          <li key={text} className="flex gap-2.5 text-xs text-muted-foreground">
            <Icon className="mt-px size-3.5 shrink-0" /> {text}
          </li>
        ))}
      </ul>
    </div>
  );
}
