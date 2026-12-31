/** The mail that was there before the AI: read once, and how far it is (docs/UI_SPEC.md §15). */
import { useQuery } from "@tanstack/react-query";
import { BookOpenCheck, Moon, Pause, TriangleAlert, type LucideIcon } from "lucide-react";

import { useDevices } from "@/features/devices/data";
import type { AiProgress_Serialize, Archive } from "@/lib/bindings";
import { isPhone } from "@/lib/platform";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";

import { Choice } from "./choice";
import { Row } from "./row";

const PACE: { value: Archive; label: string }[] = [
  { value: "calm", label: "Con calma" },
  { value: "fast", label: "Più in fretta" },
  { value: "off", label: "In pausa" },
];

const number = new Intl.NumberFormat("it-IT", { useGrouping: "always" });
const time = new Intl.DateTimeFormat("it-IT", { hour: "2-digit", minute: "2-digit" });

export function ArchiveReading() {
  const { ai } = useSettings();
  const { setAi } = useUpdateSettings();
  const { data } = useQuery({
    queryKey: ["ai", "progress"],
    queryFn: api.ai.progress,
    refetchInterval: 5000,
  });
  return (
    <div>
      <Row
        label="Leggi tutta la posta una volta"
        hint={
          isPhone
            ? "Anche quella già arrivata, dalla più recente; poi solo i messaggi nuovi. Se c'è un computer collegato ci pensa lui."
            : "Anche quella già arrivata, dalla più recente; poi solo i messaggi nuovi. Con calma lascia spazio nei limiti del piano; più in fretta li può consumare."
        }
      >
        <Choice
          label="Leggi tutta la posta una volta"
          value={ai.archive}
          options={PACE}
          onChange={(archive) => setAi({ archive })}
          className="w-40"
        />
      </Row>
      {data && data.total > 0 && ai.events !== "ask" && <Progress data={data} />}
    </div>
  );
}

function Progress({ data }: { data: AiProgress_Serialize }) {
  const others = useDevices()?.others ?? [];
  const who = others.find((d) => d.id === data.device)?.name ?? "un altro dispositivo";
  const again = data.until === null ? "tra poco" : `alle ${time.format(data.until)}`;
  const says: Record<AiProgress_Serialize["state"], [LucideIcon | null, string]> = {
    reading: [null, "Continua da sola mentre Flymail è aperta."],
    done: [BookOpenCheck, "Letta tutta: d'ora in poi solo i messaggi nuovi."],
    off: [Pause, "In pausa: ricerca e categorie possono essere incomplete."],
    tomorrow: [Moon, "Per oggi basta così: riprende domani."],
    limit: [Pause, `Raggiunti i limiti dell'AI: riprovo ${again}.`],
    trouble: [TriangleAlert, `L'AI non ha risposto: riprovo ${again}.`],
    elsewhere: [BookOpenCheck, `Ci pensa «${who}»: le card arrivano qui da sole.`],
    missing: [TriangleAlert, "Questo telefono non può leggerla da solo: collega un computer."],
  };
  const [Icon, text] = says[data.state];
  const share = data.looked / data.total;
  return (
    <div className="flex flex-col gap-1.5 pb-3.5" role="status">
      <div
        role="progressbar"
        aria-label="Posta letta dall'AI"
        aria-valuemin={0}
        aria-valuemax={data.total}
        aria-valuenow={data.looked}
        className="h-1.5 overflow-hidden rounded-full bg-border"
      >
        <div
          className="ai-fill h-full rounded-full transition-[width] duration-500"
          style={{ width: `${Math.max(share * 100, data.looked > 0 ? 1 : 0)}%` }}
        />
      </div>
      <p className="flex flex-wrap items-center gap-x-1.5 text-xs text-muted-foreground tabular">
        {Icon && <Icon className="size-3.5 shrink-0" />}
        <span className="font-medium text-foreground">
          {number.format(data.looked)} di {number.format(data.total)}
        </span>
        <span>{text}</span>
      </p>
    </div>
  );
}
