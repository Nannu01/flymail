/** Settings → Gesti (docs/UI_SPEC.md §4.3): what the four swipes do. */
import { isPhone } from "@/lib/platform";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Slider } from "@/components/ui/slider";
import { Switch } from "@/components/ui/switch";
import { SWIPE_INFO } from "@/features/mail/swipe-actions";
import type { SwipeAction } from "@/lib/bindings";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import { DEFAULT_SETTINGS } from "@/lib/settings-model";

import { Row } from "./row";

const SLOTS = [
  ["rightShort", "Verso destra, breve", "Trascina un messaggio verso destra e rilascia presto."],
  ["rightLong", "Verso destra, lungo", "Continua oltre metà della riga prima di rilasciare."],
  ["leftShort", "Verso sinistra, breve", "Trascina un messaggio verso sinistra e rilascia presto."],
  ["leftLong", "Verso sinistra, lungo", "Continua oltre metà della riga prima di rilasciare."],
] as const;

const distanceName = (d: number) =>
  d <= 0.75 ? "Sensibile" : d >= 1.35 ? "Decisa" : d === 1 ? "Normale" : "Quasi normale";

export function GesturesSection() {
  const { gestures: g } = useSettings();
  const { setGestures } = useUpdateSettings();
  return (
    <div>
      <p className="mb-3 text-sm text-muted-foreground">
        Scorri un messaggio della lista di lato,{" "}
        {isPhone ? "con un dito." : "con due dita sul trackpad o con un dito sul touch."}
        Il colore sotto la riga mostra l'azione che parte quando rilasci.
      </p>
      <Row label="Scorri per agire" htmlFor="swipe">
        <Switch
          id="swipe"
          checked={g.enabled}
          onCheckedChange={(enabled) => setGestures({ enabled })}
        />
      </Row>
      {SLOTS.map(([slot, label, hint]) => (
        <Row key={slot} label={label} hint={hint}>
          <Select
            disabled={!g.enabled}
            value={g[slot]}
            onValueChange={(v) => setGestures({ [slot]: v as SwipeAction })}
          >
            <SelectTrigger className="w-52" aria-label={label}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {(Object.keys(SWIPE_INFO) as SwipeAction[]).map((a) => {
                const { label: name, icon: Icon, color } = SWIPE_INFO[a];
                return (
                  <SelectItem key={a} value={a}>
                    {Icon && <Icon style={{ color }} strokeWidth={1.75} />} {name}
                  </SelectItem>
                );
              })}
            </SelectContent>
          </Select>
        </Row>
      ))}
      <Row
        label="Distanza"
        hint={`${distanceName(g.distance)}: quanto spostare la riga prima che l'azione scatti.`}
      >
        <Slider
          className="w-48"
          disabled={!g.enabled}
          min={60}
          max={160}
          step={10}
          value={[Math.round(g.distance * 100)]}
          onValueChange={([v]) => v !== undefined && setGestures({ distance: v / 100 })}
          aria-label="Distanza"
        />
      </Row>
      <Row
        label="Anche con il mouse"
        hint="Tieni premuto e trascina la riga di lato."
        htmlFor="swipe-mouse"
      >
        <Switch
          id="swipe-mouse"
          disabled={!g.enabled}
          checked={g.mouse}
          onCheckedChange={(mouse) => setGestures({ mouse })}
        />
      </Row>
      <Button
        variant="outline"
        size="sm"
        className="mt-4"
        onClick={() => setGestures(DEFAULT_SETTINGS.gestures)}
      >
        Ripristina i valori iniziali
      </Button>
    </div>
  );
}
