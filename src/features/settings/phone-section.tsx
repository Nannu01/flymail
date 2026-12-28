/** Settings → Telefono: what Android lets Flymail do while nobody is looking. */
import { useQueryClient } from "@tanstack/react-query";
import { Mail } from "lucide-react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { NoticeStyle, PhoneRequest } from "@/lib/bindings";
import { PHONE_KEY, usePhoneStatus } from "@/lib/phone";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { Row } from "./row";
import { Toggle } from "./toggle";

/** Minutes. Below a minute only an open connection makes sense. */
const EVERY = [1, 2, 5, 10, 15, 30, 60];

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
        <NoticeStyles
          value={data.noticeStyle}
          onChange={(style) => void api.phone.setNoticeStyle(style).then(again).catch(failed)}
        />
      </div>
      <div>
        <Row
          label="Senza limiti di batteria"
          hint={
            data.unrestricted
              ? "Android non ritarda i controlli di Flymail."
              : "Con il telefono fermo a lungo Android può far saltare qualche controllo della posta."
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
        <Row
          label="Controlla la posta"
          hint={
            data.alwaysOn
              ? "Con la connessione sempre attiva la posta arriva da sola."
              : "Con l'app chiusa, senza nessun avviso fisso. Più spesso consuma più batteria."
          }
        >
          <Select
            value={String(data.every)}
            disabled={data.alwaysOn}
            onValueChange={(v) => void api.phone.setCheckEvery(Number(v)).then(again).catch(failed)}
          >
            <SelectTrigger className="w-40" aria-label="Controlla la posta">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {[...new Set([...EVERY, data.every])]
                .sort((a, b) => a - b)
                .map((n) => (
                  <SelectItem key={n} value={String(n)}>
                    {n === 1 ? "Ogni minuto" : n === 60 ? "Ogni ora" : `Ogni ${n} minuti`}
                  </SelectItem>
                ))}
            </SelectContent>
          </Select>
        </Row>
        <Toggle
          label="Connessione sempre attiva"
          hint="La posta arriva subito anche con l'app chiusa. Android vuole un avviso fisso e consuma un po' di batteria in più."
          checked={data.alwaysOn}
          onChange={(on) => void api.phone.setAlwaysOn(on).then(again).catch(failed)}
        />
      </div>
    </div>
  );
}

const STYLES: { id: NoticeStyle; label: string; hint: string }[] = [
  {
    id: "line",
    label: "Linea accanto al nome",
    hint: "Con un avviso solo Android mette l'avatar a destra.",
  },
  {
    id: "ring",
    label: "Anello attorno all'avatar",
    hint: "L'avatar è sempre a sinistra.",
  },
];

/** How a notification tells the account, drawn as Android shows it. */
function NoticeStyles({
  value,
  onChange,
}: {
  value: NoticeStyle;
  onChange: (style: NoticeStyle) => void;
}) {
  return (
    <div data-setting="Colore dell'account negli avvisi" className="py-3.5">
      <h3 className="text-sm font-medium">Colore dell'account negli avvisi</h3>
      <p className="mt-0.5 mb-3 text-xs text-muted-foreground">
        Per capire a colpo d'occhio dove è arrivata una mail. Vale dai prossimi avvisi.
      </p>
      <div
        role="radiogroup"
        aria-label="Colore dell'account negli avvisi"
        className="flex flex-col gap-3"
      >
        {STYLES.map(({ id, label, hint }) => (
          <button
            key={id}
            type="button"
            role="radio"
            aria-checked={value === id}
            onClick={() => onChange(id)}
            className="flex flex-col gap-1.5 text-left"
          >
            <span
              className={cn(
                "flex w-full items-center gap-4 rounded-2xl border-2 bg-canvas p-3",
                value === id ? "border-primary" : "border-border",
              )}
            >
              <span
                className="avatar-initials relative flex size-10 shrink-0 items-center justify-center rounded-full text-sm font-semibold"
                style={
                  {
                    "--avatar-h": 350,
                    boxShadow:
                      id === "ring"
                        ? "0 0 0 2px var(--canvas), 0 0 0 4.5px var(--account-red)"
                        : undefined,
                  } as React.CSSProperties
                }
              >
                MR
                <span className="absolute -right-1.5 -bottom-1.5 flex size-5 items-center justify-center rounded-full border-2 border-canvas bg-[#2f5be0] text-white">
                  <Mail className="size-2.5" strokeWidth={2.5} />
                </span>
              </span>
              <span className="flex min-w-0 flex-col text-sm">
                <span className="flex items-center gap-1.5">
                  {id === "line" && (
                    <span
                      className="h-4 w-1 shrink-0 rounded-full"
                      style={{ background: "var(--account-red)" }}
                    />
                  )}
                  <span className="font-semibold">Mario Rossi</span>
                  <span className="truncate text-xs text-muted-foreground">Università · 11:49</span>
                </span>
                <span className="truncate text-muted-foreground">Esame di Reti: date appello</span>
              </span>
            </span>
            <span className="text-xs">
              {label}. <span className="text-muted-foreground">{hint}</span>
            </span>
          </button>
        ))}
      </div>
    </div>
  );
}
