/** Settings → Telefono: what Android lets Flymail do while nobody is looking. */
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import type { PhoneRequest } from "@/lib/bindings";
import { PHONE_KEY, usePhoneStatus } from "@/lib/phone";
import { api } from "@/lib/tauri";

import { Row } from "./row";
import { Toggle } from "./toggle";

const failed = () => toast.error("Il telefono non ha risposto. Riprova.");

export function PhoneSection() {
  const { data } = usePhoneStatus();
  const client = useQueryClient();
  const again = () => client.invalidateQueries({ queryKey: PHONE_KEY });
  const ask = (what: PhoneRequest) => () => void api.phone.ask(what).then(again).catch(failed);
  if (!data) return null;
  return (
    <div className="flex flex-col gap-6">
      <div>
        <Row
          label="Avvisi"
          hint={
            data.notifications
              ? "Consentiti. Che cosa ti avvisa si sceglie in Notifiche."
              : "Android li sta bloccando: né posta né promemoria possono avvisarti."
          }
        >
          {data.notifications ? (
            <span className="text-sm text-muted-foreground">Attivi</span>
          ) : (
            <Button size="sm" onClick={ask("notifications")}>
              Consenti
            </Button>
          )}
        </Row>
        <Row
          label="Suoni e tipi di avviso"
          hint="Suono, vibrazione e schermata di blocco, per posta, eventi e promemoria."
        >
          <Button size="sm" variant="outline" onClick={ask("notificationSettings")}>
            Apri
          </Button>
        </Row>
      </div>
      <div>
        <Row
          label="Senza limiti di batteria"
          hint={
            data.unrestricted
              ? "Android non ritarda i controlli di Flymail."
              : "Con il telefono fermo Android può ritardare anche di ore la posta nuova."
          }
        >
          {data.unrestricted ? (
            <span className="text-sm text-muted-foreground">Attivo</span>
          ) : (
            <Button size="sm" variant="outline" onClick={ask("unrestricted")}>
              Consenti
            </Button>
          )}
        </Row>
        <Toggle
          label="Connessione sempre attiva"
          hint="La posta arriva subito anche con l'app chiusa. Android vuole un avviso fisso e consuma un po' di batteria in più. Senza, Flymail controlla circa ogni 15 minuti."
          checked={data.alwaysOn}
          onChange={(on) => void api.phone.setAlwaysOn(on).then(again).catch(failed)}
        />
      </div>
    </div>
  );
}
