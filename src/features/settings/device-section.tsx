/** Settings → Specifiche del dispositivo: what is only of a computer, or only of a phone. */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { isPhone } from "@/lib/platform";
import { useSettings, useSidebarCollapsed, useUpdateSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";

import { Choice } from "./choice";
import { PhoneSection } from "./phone-section";
import { Row } from "./row";
import { Toggle } from "./toggle";

const SYSTEM = ["system"];

export const DeviceSection = () => (isPhone ? <PhoneSection /> : <ComputerSection />);

function ComputerSection() {
  const { general, appearance, compose, gestures } = useSettings();
  const collapsed = useSidebarCollapsed();
  const { setGeneral, setAppearance, setCompose, setGestures } = useUpdateSettings();
  const client = useQueryClient();
  const { data: system } = useQuery({ queryKey: SYSTEM, queryFn: api.system.status });

  // macOS asks the user on its own: look again when they are back.
  useEffect(() => {
    const again = () => void client.invalidateQueries({ queryKey: SYSTEM });
    window.addEventListener("focus", again);
    return () => window.removeEventListener("focus", again);
  }, [client]);

  const autostart = async (on: boolean) => {
    try {
      await api.system.setAutostart(on);
    } catch {
      toast.error("Il sistema non ha permesso di cambiare l'avvio automatico");
    }
    await client.invalidateQueries({ queryKey: SYSTEM });
  };

  return (
    <div className="flex flex-col gap-8">
      <div>
        <Toggle
          label="Apri Flymail all'accensione del computer"
          hint="Così avvisi e promemoria arrivano sempre."
          checked={system?.autostart ?? false}
          onChange={(on) => void autostart(on)}
        />
        {system?.autostart && (
          <Toggle
            label="Senza aprire la finestra"
            hint="Resta nella barra dei menu, pronto quando ti serve."
            checked={general.startHidden}
            onChange={(startHidden) => setGeneral({ startHidden })}
          />
        )}
        {system && system.mailApp !== null && (
          <Row
            label="App predefinita per la posta"
            hint="I link agli indirizzi email aprono un nuovo messaggio in Flymail."
          >
            {system.mailApp ? (
              <span className="text-sm text-muted-foreground">È Flymail</span>
            ) : (
              <Button size="sm" variant="outline" onClick={() => void api.system.becomeMailApp()}>
                Usa Flymail
              </Button>
            )}
          </Row>
        )}
      </div>
      <div>
        <Row label="Pannello di lettura" hint="Dove si apre la conversazione scelta nella lista.">
          <Choice
            label="Pannello di lettura"
            value={appearance.readingPane}
            options={[
              { value: "right", label: "A destra" },
              { value: "bottom", label: "Sotto la lista" },
              { value: "off", label: "Nessuno (pagina intera)" },
            ]}
            onChange={(readingPane) => setAppearance({ readingPane })}
          />
        </Row>
        <Toggle
          label="Barra laterale compressa"
          hint="Solo icone. Anche con ⌘\ o Ctrl+\."
          checked={collapsed}
          onChange={(sidebarCollapsed) => setAppearance({ sidebarCollapsed })}
        />
        <Toggle
          label="Apri a schermo intero"
          hint="I nuovi messaggi occupano tutta l'area accanto alla barra laterale."
          checked={compose.fullScreen}
          onChange={(fullScreen) => setCompose({ fullScreen })}
        />
        <Toggle
          label="Anche con il mouse"
          hint="Per i gesti della lista: tieni premuto e trascina la riga di lato."
          disabled={!gestures.enabled}
          checked={gestures.mouse}
          onChange={(mouse) => setGestures({ mouse })}
        />
      </div>
      <Row label="Cartella dei dati" hint="Il database cifrato e i registri.">
        <Button
          size="sm"
          variant="outline"
          onClick={() =>
            void api.system
              .openDataFolder()
              .catch(() => toast.error("Non è stato possibile aprire la cartella"))
          }
        >
          Apri
        </Button>
      </Row>
    </div>
  );
}
