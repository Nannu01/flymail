/** Settings → Composizione (docs/UI_SPEC.md §8). */
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { useSettings, useUpdateSettings } from "@/lib/settings";

import { Choice } from "./choice";
import { Row } from "./row";

const UNDO = [0, 5, 10, 20, 30, 45, 60];

export function ComposeSection() {
  const { compose: c } = useSettings();
  const { setCompose } = useUpdateSettings();
  return (
    <div>
      <Row
        label="Tempo per annullare l'invio"
        hint="Il messaggio parte dopo questo tempo: fino ad allora puoi riprenderlo."
      >
        <Select
          value={String(c.undoSeconds)}
          onValueChange={(v) => setCompose({ undoSeconds: Number(v) })}
        >
          <SelectTrigger className="w-40" aria-label="Tempo per annullare l'invio">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {[...new Set([...UNDO, c.undoSeconds])]
              .sort((a, b) => a - b)
              .map((s) => (
                <SelectItem key={s} value={String(s)}>
                  {s === 0 ? "Nessuno" : `${s} secondi`}
                </SelectItem>
              ))}
          </SelectContent>
        </Select>
      </Row>
      <Row label="Risposta predefinita" hint="Il primo pulsante della conversazione e il tasto R.">
        <Choice
          label="Risposta predefinita"
          value={c.replyAll ? "all" : "one"}
          options={[
            { value: "one", label: "Rispondi" },
            { value: "all", label: "Rispondi a tutti" },
          ]}
          onChange={(v) => setCompose({ replyAll: v === "all" })}
        />
      </Row>
      <Row
        label="Apri a schermo intero"
        hint="I nuovi messaggi occupano tutta l'area accanto alla barra laterale."
        htmlFor="compose-full"
      >
        <Switch
          id="compose-full"
          checked={c.fullScreen}
          onCheckedChange={(fullScreen) => setCompose({ fullScreen })}
        />
      </Row>
      <Row
        label="Promemoria allegati"
        hint="Avvisa se parli di un allegato ma non ce ne sono."
        htmlFor="compose-attachments"
      >
        <Switch
          id="compose-attachments"
          checked={c.attachmentReminder}
          onCheckedChange={(attachmentReminder) => setCompose({ attachmentReminder })}
        />
      </Row>
      <Row
        label="Avviso per destinatari esterni"
        hint="Quando rispondi a tutti, mostra chi è fuori dal dominio della tua organizzazione."
        htmlFor="compose-external"
      >
        <Switch
          id="compose-external"
          checked={c.externalWarning}
          onCheckedChange={(externalWarning) => setCompose({ externalWarning })}
        />
      </Row>
    </div>
  );
}
