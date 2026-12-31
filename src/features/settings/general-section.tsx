/** Settings → Generale: what one sees first, questions before big changes. */
import { useSettings, useUpdateSettings } from "@/lib/settings";

import { Choice } from "./choice";
import { Row } from "./row";
import { Toggle } from "./toggle";

export function GeneralSection() {
  const { general } = useSettings();
  const { setGeneral } = useUpdateSettings();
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
      <Toggle
        label="Conferma le azioni su molte conversazioni"
        hint="Chiede prima di archiviarne, spostarne o cestinarne 20 o più insieme."
        checked={general.confirmBulk}
        onChange={(confirmBulk) => setGeneral({ confirmBulk })}
      />
    </div>
  );
}
