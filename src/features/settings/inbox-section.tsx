/** Settings → Posta in arrivo (docs/UI_SPEC.md §4.2, §12): Smart Inbox layout and rules. */
import { useQueryClient } from "@tanstack/react-query";
import {
  Inbox as InboxIcon,
  LayoutList,
  List,
  OctagonAlert,
  Rows3,
  Trash2,
  type LucideIcon,
} from "lucide-react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { Slider } from "@/components/ui/slider";
import { Switch } from "@/components/ui/switch";
import { CATEGORY_INFO } from "@/features/mail/categories";
import { mailKeys, useCategoryRules, useLessons } from "@/features/mail/data";
import { isPhone } from "@/lib/platform";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import type { Inbox } from "@/lib/settings-model";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { Choice } from "./choice";
import { Row } from "./row";
import { Toggle } from "./toggle";

const LAYOUTS: { value: Inbox["layout"]; label: string; hint: string; icon: LucideIcon }[] = [
  {
    value: "sections",
    label: "A sezioni",
    hint: "Le categorie una sotto l'altra, con i messaggi più recenti.",
    icon: Rows3,
  },
  {
    value: "tabs",
    label: "A schede",
    hint: "Un elenco solo, da filtrare per categoria.",
    icon: LayoutList,
  },
  { value: "classic", label: "Classica", hint: "Tutto in ordine di data.", icon: List },
];

const READ_AFTER = [
  { value: 0, label: "Subito" },
  { value: 2, label: "Dopo 2 secondi" },
  { value: 5, label: "Dopo 5 secondi" },
  { value: 10, label: "Dopo 10 secondi" },
  { value: null, label: "Mai da sola" },
];

export function InboxSection() {
  const { inbox } = useSettings();
  const { setInbox } = useUpdateSettings();
  const sections = inbox.layout === "sections";
  return (
    <div className="flex flex-col gap-8">
      <div>
        <div role="radiogroup" aria-label="Vista" className="mb-3 grid grid-cols-3 gap-3">
          {LAYOUTS.map(({ value, label, hint, icon: Icon }) => (
            <button
              key={value}
              role="radio"
              aria-checked={inbox.layout === value}
              onClick={() => setInbox({ layout: value })}
              className={cn(
                "flex flex-col gap-1.5 rounded-xl border-2 p-3.5 text-left transition-colors",
                inbox.layout === value ? "border-primary" : "hover:border-muted-foreground/40",
              )}
            >
              <Icon className="size-5 text-muted-foreground" strokeWidth={1.75} />
              <span className="text-sm font-medium">{label}</span>
              <span className="text-xs text-muted-foreground">{hint}</span>
            </button>
          ))}
        </div>
        {sections && (
          <>
            <Row label="Messaggi per sezione" hint={`${inbox.perSection} messaggi`}>
              <Slider
                className="w-48"
                min={3}
                max={20}
                step={1}
                value={[inbox.perSection]}
                onValueChange={([v]) => v !== undefined && setInbox({ perSection: v })}
                aria-label="Messaggi per sezione"
              />
            </Row>
            <Row
              label={'Gruppo "Lette" in fondo'}
              hint="Le categorie mostrano solo i messaggi da leggere; quelli letti si raccolgono in fondo."
              htmlFor="read-group"
            >
              <Switch
                id="read-group"
                checked={inbox.readGroup}
                onCheckedChange={(readGroup) => setInbox({ readGroup })}
              />
            </Row>
          </>
        )}
      </div>
      <div>
        <Row label="Segna come letta" hint="Quando apri una conversazione.">
          <Choice
            label="Segna come letta"
            value={inbox.readAfter}
            options={READ_AFTER}
            onChange={(readAfter) => setInbox({ readAfter })}
          />
        </Row>
        <Row label="Dopo averla archiviata o cestinata" hint="Che cosa mostrare al suo posto.">
          <Choice
            label="Dopo averla archiviata o cestinata"
            value={inbox.afterAction}
            options={[
              { value: "next", label: "La successiva" },
              { value: "previous", label: "La precedente" },
              { value: "list", label: "Solo l'elenco" },
            ]}
            onChange={(afterAction) => setInbox({ afterAction })}
          />
        </Row>
        <Toggle
          label="Messaggi più recenti in alto"
          hint="Nelle conversazioni con più messaggi."
          checked={inbox.newestFirst}
          onChange={(newestFirst) => setInbox({ newestFirst })}
        />
      </div>
      <Rules />
      <Lessons />
    </div>
  );
}

function Rules() {
  const client = useQueryClient();
  const { data: rules = [] } = useCategoryRules();
  const remove = async (id: number) => {
    try {
      await api.mail.deleteCategoryRule(id);
      await client.invalidateQueries({ queryKey: mailKeys.rules });
    } catch {
      toast.error("Non è stato possibile togliere la regola");
    }
  };
  return (
    <div>
      <h3 className="text-sm font-medium">Regole</h3>
      <p className="mt-0.5 mb-2 text-xs text-muted-foreground">
        Si creano{" "}
        {isPhone
          ? "da un messaggio aperto: Altro, «Cambia categoria…», «Vale per»"
          : "con un clic destro su un messaggio: la categoria, poi «Sempre per questo mittente»"}
        . Se ne togli una, i messaggi già spostati restano dove sono.
      </p>
      {rules.length === 0 ? (
        <p className="rounded-[10px] border border-dashed px-3 py-4 text-center text-sm text-muted-foreground">
          Nessuna regola
        </p>
      ) : (
        <ul className="divide-y rounded-[10px] border">
          {rules.map((r) => {
            const { label, icon: Icon, tone } = CATEGORY_INFO[r.category];
            return (
              <li key={r.id} className="flex items-center gap-3 py-1.5 pr-1.5 pl-3 text-sm">
                <span className="min-w-0 flex-1 truncate">
                  {r.scope === "domain" ? `Tutti da @${r.value}` : r.value}
                </span>
                <span className="flex items-center gap-1.5 text-muted-foreground">
                  <Icon className={cn("size-4", tone)} strokeWidth={1.75} /> {label}
                </span>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  aria-label={`Togli la regola per ${r.value}`}
                  className="text-muted-foreground hover:text-destructive"
                  onClick={() => void remove(r.id)}
                >
                  <Trash2 />
                </Button>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

/** What the app has learned from the corrections: always visible, and it can be forgotten. */
function Lessons() {
  const client = useQueryClient();
  const { data } = useLessons();
  const forget = async (run: () => Promise<void>) => {
    try {
      await run();
      await client.invalidateQueries({ queryKey: mailKeys.lessons });
    } catch {
      toast.error("Non è stato possibile dimenticarlo");
    }
  };
  const rows = [
    ...(data?.spam ?? []).map((l) => ({
      key: `spam:${l.sender}`,
      sender: l.sender,
      detail: "",
      label: l.spam ? "Spam" : "Non è spam",
      icon: l.spam ? OctagonAlert : InboxIcon,
      tone: l.spam ? "text-destructive" : "text-success",
      forget: () => api.mail.forgetSpamLesson(l.sender),
    })),
    ...(data?.categories ?? []).map((l) => ({
      key: String(l.id),
      sender: l.sender,
      detail: l.subject,
      ...CATEGORY_INFO[l.category],
      forget: () => api.mail.forgetLesson(l.id),
    })),
  ];
  return (
    <div>
      <h3 className="text-sm font-medium">Imparato dalle tue correzioni</h3>
      <p className="mt-0.5 mb-2 text-xs text-muted-foreground">
        Quando cambi categoria a un messaggio, segnali uno spam o ne riporti uno in arrivo, i
        prossimi dello stesso mittente seguono la correzione, prima di tutto quelli con un oggetto
        simile. Dallo spam escono da soli solo se il server conferma che il mittente è autentico.
      </p>
      {rows.length === 0 ? (
        <p className="rounded-[10px] border border-dashed px-3 py-4 text-center text-sm text-muted-foreground">
          Ancora niente
        </p>
      ) : (
        <ul className="max-h-80 divide-y overflow-y-auto rounded-[10px] border">
          {rows.map(({ key, sender, detail, label, icon: Icon, tone, forget: run }) => (
            <li key={key} className="flex items-center gap-3 py-1.5 pr-1.5 pl-3 text-sm">
              <span className="min-w-0 flex-1">
                <span className="block truncate">{sender}</span>
                {detail && (
                  <span className="block truncate text-xs text-muted-foreground">
                    Oggetti come «{detail}»
                  </span>
                )}
              </span>
              <span className="flex shrink-0 items-center gap-1.5 text-muted-foreground">
                <Icon className={cn("size-4", tone)} strokeWidth={1.75} /> {label}
              </span>
              <Button
                variant="ghost"
                size="icon-sm"
                aria-label={`Dimentica la correzione per ${sender}`}
                className="text-muted-foreground hover:text-destructive"
                onClick={() => void forget(run)}
              >
                <Trash2 />
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
