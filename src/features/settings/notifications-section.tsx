/** Settings → Notifiche: what deserves to interrupt, and when. */
import { BellRing } from "lucide-react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { useMailAccounts } from "@/features/mail/data";
import { isPhone } from "@/lib/platform";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";

import { CategoryChoice } from "./category-choice";
import { Choice } from "./choice";
import { Row } from "./row";
import { Toggle } from "./toggle";

const HOURS = Array.from({ length: 24 }, (_, h) => ({
  value: h,
  label: `${String(h).padStart(2, "0")}:00`,
}));

function wanted(n: { mail: boolean; everything: boolean }): string {
  if (!n.mail) return "Nessun avviso per la posta.";
  if (n.everything)
    return "Ogni messaggio che arriva, anche quelli che un filtro sposta fuori dalla posta in arrivo.";
  return "Quando arriva posta e non stai guardando Flymail. Il resto arriva senza disturbare.";
}

export function NotificationsSection() {
  const { notifications: n } = useSettings();
  const { setNotifications } = useUpdateSettings();
  const { accounts } = useMailAccounts();
  return (
    <div className="flex flex-col gap-8">
      <div>
        <Row label="Avvisami per" hint={wanted(n)}>
          <CategoryChoice
            label="Categorie da notificare"
            value={n.mail && !n.everything ? n.categories : []}
            onChange={(categories) =>
              setNotifications(
                categories.length > 0
                  ? { mail: true, everything: false, categories }
                  : { mail: false },
              )
            }
            all={{
              on: n.mail && n.everything,
              choose: () => setNotifications({ mail: true, everything: true }),
            }}
            none={{ on: !n.mail, choose: () => setNotifications({ mail: false }) }}
          />
        </Row>
        {n.mail && (
          <Toggle
            label="Anteprima del messaggio"
            hint="Se è spenta, l'avviso dice solo che c'è posta: né chi scrive né che cosa."
            checked={n.preview}
            onChange={(preview) => setNotifications({ preview })}
          />
        )}
      </div>

      {n.mail && accounts.length > 1 && (
        <div>
          <h3 className="mb-1 text-sm font-medium">Avvisi per account</h3>
          {accounts.map((a) => (
            <Toggle
              key={a.id}
              label={a.label}
              hint={a.email}
              checked={!n.muted.includes(a.id)}
              onChange={(on) =>
                setNotifications({
                  muted: on ? n.muted.filter((id) => id !== a.id) : [...n.muted, a.id],
                })
              }
            />
          ))}
        </div>
      )}

      <div>
        <Toggle
          label="Eventi del calendario"
          hint="Ai promemoria che hai scelto per ogni evento."
          checked={n.events}
          onChange={(events) => setNotifications({ events })}
        />
        <Toggle
          label="Ricorda dopo"
          hint="Quando una conversazione torna nella posta in arrivo."
          checked={n.reminders}
          onChange={(reminders) => setNotifications({ reminders })}
        />
        <Toggle label="Suono" checked={n.sound} onChange={(sound) => setNotifications({ sound })} />
        <Toggle
          label="Ore di silenzio"
          hint="La posta non avvisa; gli eventi sì, ma senza suono."
          checked={n.quiet}
          onChange={(quiet) => setNotifications({ quiet })}
        />
        {n.quiet && (
          <Row label="Dalle, alle" hint="Anche a cavallo della mezzanotte.">
            <div className="flex items-center gap-2">
              <Choice
                label="Inizio delle ore di silenzio"
                className="w-24"
                value={n.quietFrom}
                options={HOURS}
                onChange={(quietFrom) => setNotifications({ quietFrom })}
              />
              <Choice
                label="Fine delle ore di silenzio"
                className="w-24"
                value={n.quietTo}
                options={HOURS}
                onChange={(quietTo) => setNotifications({ quietTo })}
              />
            </div>
          </Row>
        )}
      </div>

      <div className="flex items-center gap-4 rounded-xl border p-4">
        <BellRing className="size-5 shrink-0 text-primary" strokeWidth={1.75} />
        <p className="flex-1 text-xs text-muted-foreground">
          Se la prova non compare, il sistema blocca gli avvisi di Flymail: li riattivi nelle
          impostazioni del {isPhone ? "telefono" : "computer"}, alla voce Notifiche.
        </p>
        <Button
          size="sm"
          variant="outline"
          onClick={() =>
            api.system.tryNotification().catch(() => toast.error("Non è stato possibile provare"))
          }
        >
          Prova
        </Button>
      </div>
    </div>
  );
}
