/** Settings → Avanzate: logs, data folder, search index, taking the settings elsewhere. */
import { useQueryClient } from "@tanstack/react-query";
import { Loader2 } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import type { CommandError } from "@/lib/bindings";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";

import { Row } from "./row";
import { Toggle } from "./toggle";

const many = (n: number, one: string, more: string) =>
  `${n.toLocaleString("it-IT")} ${n === 1 ? one : more}`;

export function AdvancedSection() {
  const client = useQueryClient();
  const { general } = useSettings();
  const { setGeneral } = useUpdateSettings();
  const [busy, setBusy] = useState<string | null>(null);

  const run = (id: string, work: () => Promise<string | null>, failed: string) => async () => {
    setBusy(id);
    try {
      const done = await work();
      if (done) toast.success(done);
    } catch (e) {
      const invalid = (e as CommandError | undefined)?.kind === "invalid";
      toast.error(invalid ? "Questo file non contiene impostazioni di Flymail" : failed);
    } finally {
      setBusy(null);
    }
  };
  const button = (id: string, text: string, onClick: () => void) => (
    <Button size="sm" variant="outline" disabled={busy !== null} onClick={onClick}>
      {busy === id && <Loader2 className="animate-spin" />} {text}
    </Button>
  );

  return (
    <div className="flex flex-col gap-8">
      <div>
        <Row
          label="Esporta le impostazioni"
          hint="Preferenze, firme, modelli e regole in un file. Senza account, password o messaggi."
        >
          {button(
            "export",
            "Esporta…",
            run(
              "export",
              async () => ((await api.system.exportSettings()) ? "Impostazioni esportate" : null),
              "Non è stato possibile salvare il file",
            ),
          )}
        </Row>
        <Row
          label="Importa le impostazioni"
          hint="Le preferenze del file prendono il posto di queste; firme, modelli e regole si aggiungono."
        >
          {button(
            "import",
            "Importa…",
            run(
              "import",
              async () => {
                const done = await api.system.importSettings();
                if (!done) return null;
                await client.invalidateQueries();
                return `Impostazioni importate, con ${many(done.signatures, "firma", "firme")}, ${many(done.templates, "modello", "modelli")} e ${many(done.rules, "regola", "regole")}`;
              },
              "Non è stato possibile leggere il file",
            ),
          )}
        </Row>
      </div>

      <div>
        <Row
          label="Ricostruisci l'indice di ricerca"
          hint="Se la ricerca non trova messaggi che ci sono. Può durare qualche minuto."
        >
          {button(
            "index",
            "Ricostruisci",
            run(
              "index",
              async () =>
                `Indice ricostruito: ${many(await api.system.rebuildIndex(), "messaggio", "messaggi")}`,
              "Non è stato possibile ricostruire l'indice",
            ),
          )}
        </Row>
        <Row
          label="Svuota la cache"
          hint="Immagini dei mittenti e allegati appena visti: si riscaricano quando servono."
        >
          {button(
            "cache",
            "Svuota",
            run(
              "cache",
              async () => {
                await api.system.clearCache();
                return "Cache svuotata";
              },
              "Non è stato possibile svuotare la cache",
            ),
          )}
        </Row>
      </div>

      <div>
        <Toggle
          label="Registro dettagliato"
          hint="Aiuta a capire un problema. Non contiene mai messaggi, indirizzi o password."
          checked={general.detailedLogs}
          onChange={(detailedLogs) => setGeneral({ detailedLogs })}
        />
        <Row label="Cartella dei dati" hint="Il database cifrato e i registri.">
          {button(
            "folder",
            "Apri",
            run(
              "folder",
              async () => {
                await api.system.openDataFolder();
                return null;
              },
              "Non è stato possibile aprire la cartella",
            ),
          )}
        </Row>
      </div>
    </div>
  );
}
