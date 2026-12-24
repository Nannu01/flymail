/** Settings → Posta in arrivo (docs/UI_SPEC.md §4.2, §12): Smart Inbox layout and rules. */
import { useQueryClient } from "@tanstack/react-query";
import { LayoutList, List, Rows3, Trash2, type LucideIcon } from "lucide-react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { Slider } from "@/components/ui/slider";
import { Switch } from "@/components/ui/switch";
import { CATEGORY_INFO } from "@/features/mail/categories";
import { mailKeys, useCategoryRules } from "@/features/mail/data";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import type { Inbox } from "@/lib/settings-model";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { Row } from "./row";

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
      <Rules />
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
        Si creano con un clic destro su un messaggio: "Sposta in…", poi "Sempre per questo
        mittente". Se ne togli una, i messaggi già spostati restano dove sono.
      </p>
      {rules.length === 0 ? (
        <p className="rounded-[10px] border border-dashed px-3 py-4 text-center text-sm text-muted-foreground">
          Nessuna regola
        </p>
      ) : (
        <ul className="divide-y rounded-[10px] border">
          {rules.map((r) => {
            const { label, icon: Icon } = CATEGORY_INFO[r.category];
            return (
              <li key={r.id} className="flex items-center gap-3 py-1.5 pr-1.5 pl-3 text-sm">
                <span className="min-w-0 flex-1 truncate">
                  {r.scope === "domain" ? `Tutti da @${r.value}` : r.value}
                </span>
                <span className="flex items-center gap-1.5 text-muted-foreground">
                  <Icon className="size-4" strokeWidth={1.75} /> {label}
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
