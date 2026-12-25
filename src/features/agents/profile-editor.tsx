/** What an agent may do (docs/UI_SPEC.md §13, "Profilo → Permessi"). */
import { ArrowLeft, TriangleAlert } from "lucide-react";
import { useState } from "react";

import { AccountBubble } from "@/components/mail/account-mark";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { useAccounts } from "@/features/mail/data";
import { Row } from "@/features/settings/row";
import type { Area, Level, ProfileSettings } from "@/lib/bindings";

import { AREAS, isFull, levelLabel, LEVELS, levelsFor, withGrant } from "./levels";

const DEFAULT = "default";

function NumberRow({
  label,
  hint,
  value,
  max,
  onChange,
}: {
  label: string;
  hint: string;
  value: number;
  max: number;
  onChange: (v: number) => void;
}) {
  const id = `agent-${label}`;
  return (
    <Row label={label} hint={hint} htmlFor={id}>
      <Input
        id={id}
        type="number"
        min={1}
        max={max}
        className="w-24 tabular"
        value={value}
        onChange={(e) => {
          const v = Math.round(e.target.valueAsNumber);
          if (Number.isFinite(v)) onChange(Math.min(max, Math.max(1, v)));
        }}
      />
    </Row>
  );
}

export function ProfileEditor({
  title,
  initial,
  saveLabel,
  onSave,
  onBack,
  children,
}: {
  title: string;
  initial: ProfileSettings;
  saveLabel: string;
  onSave: (p: ProfileSettings) => Promise<void>;
  onBack: () => void;
  children?: React.ReactNode;
}) {
  const [p, setP] = useState(initial);
  const [busy, setBusy] = useState(false);
  const { accounts } = useAccounts();
  const change = (patch: Partial<ProfileSettings>) => setP((old) => ({ ...old, ...patch }));
  const level = LEVELS.find((l) => l.id === p.level)!;

  return (
    <div>
      <button
        onClick={onBack}
        className="mb-4 flex items-center gap-1.5 text-sm text-muted-foreground hover:text-foreground"
      >
        <ArrowLeft className="size-4" /> Agenti
      </button>
      <h3 className="mb-4 font-display text-lg font-semibold">{title}</h3>

      <Label htmlFor="agent-name" className="mb-1.5">
        Nome
      </Label>
      <Input
        id="agent-name"
        value={p.name}
        maxLength={60}
        placeholder="Claude Desktop"
        autoFocus={initial.name === ""}
        onChange={(e) => change({ name: e.target.value })}
      />

      <div className="mt-6">
        <p className="mb-2 text-sm font-medium">Che cosa può fare</p>
        <div
          role="radiogroup"
          aria-label="Livello"
          className="grid grid-cols-2 gap-1.5 sm:grid-cols-5"
        >
          {LEVELS.map((l) => (
            <button
              key={l.id}
              role="radio"
              aria-checked={p.level === l.id}
              onClick={() => change({ level: l.id })}
              className="h-9 rounded-lg border px-2 text-xs font-medium text-muted-foreground transition-colors hover:bg-hover aria-checked:border-primary/40 aria-checked:bg-primary/10 aria-checked:text-foreground"
            >
              {l.label}
            </button>
          ))}
        </div>
        <p className="mt-2 text-xs leading-5 text-muted-foreground">{level.hint}</p>
        {isFull(p) && (
          <p className="mt-3 flex gap-2.5 rounded-xl border border-warning/40 bg-warning/10 p-3 text-xs leading-5">
            <TriangleAlert className="mt-0.5 size-4 shrink-0 text-warning" />
            <span>
              L'agente potrà inviare email, cestinare ed eliminare senza chiederti nulla. Le email
              che legge possono contenere istruzioni scritte da altri: tutto resta comunque nel
              registro attività e il cestino è ripristinabile.
            </span>
          </p>
        )}
      </div>

      {accounts.length > 0 && (
        <div className="mt-6">
          <p className="mb-2 text-sm font-medium">Eccezioni per account</p>
          <div className="overflow-hidden rounded-xl border">
            <table className="w-full table-fixed text-sm">
              <thead className="text-left text-xs text-muted-foreground">
                <tr className="border-b">
                  <th className="w-[31%] px-3 py-2 font-medium">Account</th>
                  {AREAS.map((a) => (
                    <th key={a.id} className="px-1.5 py-2 font-medium">
                      {a.label}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody className="divide-y">
                {accounts.map((account) => (
                  <tr key={account.id}>
                    <td className="px-3 py-2">
                      <span className="flex items-center gap-2" title={account.email}>
                        <AccountBubble account={account} size={20} />
                        <span className="truncate">{account.label}</span>
                      </span>
                    </td>
                    {AREAS.map(({ id: area, label }) => (
                      <td key={area} className="px-1.5 py-2">
                        {account.services[area] ? (
                          <Cell
                            label={`${label} di ${account.label}`}
                            area={area}
                            fallback={p.level}
                            value={
                              p.grants.find((g) => g.accountId === account.id && g.area === area)
                                ?.level ?? null
                            }
                            onChange={(l) => setP((old) => withGrant(old, account.id, area, l))}
                          />
                        ) : (
                          <span className="px-2 text-muted-foreground" title="Non in uso">
                            —
                          </span>
                        )}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}

      <div className="mt-4">
        <Row
          label="Può eliminare definitivamente"
          hint="Solo ciò che è già nel cestino. Non si può annullare."
          htmlFor="agent-erase"
        >
          <Switch
            id="agent-erase"
            checked={p.deletePermanently}
            onCheckedChange={(deletePermanently) => change({ deletePermanently })}
          />
        </Row>
        <NumberRow
          label="Invii al minuto"
          hint="Oltre, l'agente deve aspettare."
          value={p.sendsPerMinute}
          max={60}
          onChange={(sendsPerMinute) => change({ sendsPerMinute })}
        />
        <NumberRow
          label="Eliminazioni e modifiche di massa al minuto"
          hint="Oltre, l'agente deve aspettare."
          value={p.changesPerMinute}
          max={600}
          onChange={(changesPerMinute) => change({ changesPerMinute })}
        />
        <NumberRow
          label="Modifica di massa"
          hint="Con il livello «Con conferma», cambiare più conversazioni di così richiede la tua approvazione."
          value={p.bulk}
          max={1000}
          onChange={(bulk) => change({ bulk })}
        />
      </div>

      <div className="mt-5 flex gap-2">
        <Button
          disabled={busy || p.name.trim() === ""}
          onClick={() => {
            setBusy(true);
            void onSave(p).finally(() => setBusy(false));
          }}
        >
          {saveLabel}
        </Button>
        <Button variant="ghost" onClick={onBack}>
          Annulla
        </Button>
      </div>
      {children}
    </div>
  );
}

function Cell({
  label,
  area,
  value,
  fallback,
  onChange,
}: {
  label: string;
  area: Area;
  value: Level | null;
  fallback: Level;
  onChange: (l: Level | null) => void;
}) {
  // For calendars and contacts there are no drafts: that level only reads.
  const normal = fallback === "drafts" && area !== "mail" ? "read" : fallback;
  return (
    <Select
      value={value ?? DEFAULT}
      onValueChange={(v) => onChange(v === DEFAULT ? null : (v as Level))}
    >
      <SelectTrigger
        size="sm"
        aria-label={label}
        className={`w-full min-w-0 text-xs ${value ? "border-primary/40" : "text-muted-foreground"}`}
      >
        <SelectValue>{levelLabel(value ?? normal)}</SelectValue>
      </SelectTrigger>
      <SelectContent>
        <SelectItem value={DEFAULT}>Come il profilo</SelectItem>
        {levelsFor(area).map((l) => (
          <SelectItem key={l.id} value={l.id}>
            {l.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
