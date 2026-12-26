/** Settings → Generale: starting, the system, questions before big changes. */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";

import { Choice } from "./choice";
import { Row } from "./row";
import { Toggle } from "./toggle";

const SYSTEM = ["system"];

export function GeneralSection() {
  const { general } = useSettings();
  const { setGeneral } = useUpdateSettings();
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
        <Row label="All'avvio mostra" hint="La Home riassume la giornata prima di aprire la posta.">
          <Choice
            label="All'avvio mostra"
            value={general.start}
            options={[
              { value: "inbox", label: "Posta in arrivo" },
              { value: "home", label: "Home" },
            ]}
            onChange={(start) => setGeneral({ start })}
          />
        </Row>
        <Toggle
          label="Home tra le sezioni"
          checked={general.showHome}
          onChange={(showHome) => setGeneral({ showHome })}
        />
      </div>
      <div className="empty:hidden">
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
      <Toggle
        label="Conferma le azioni su molte conversazioni"
        hint="Chiede prima di archiviarne, spostarne o cestinarne 20 o più insieme."
        checked={general.confirmBulk}
        onChange={(confirmBulk) => setGeneral({ confirmBulk })}
      />
    </div>
  );
}
