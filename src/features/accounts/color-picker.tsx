import { Check, Pipette } from "lucide-react";
import { useState } from "react";

import { Input } from "@/components/ui/input";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Slider } from "@/components/ui/slider";
import {
  ACCOUNT_PALETTE,
  accountColorCss,
  accountInkCss,
  CUSTOM_C,
  CUSTOM_L,
  customColor,
  parseCustomColor,
  type AccountColor,
} from "@/lib/colors";
import { hexToOklch, oklchToHex, type Oklch } from "@/lib/oklch";
import { cn } from "@/lib/utils";

const SWATCH =
  "flex size-6 items-center justify-center rounded-full text-white transition-transform hover:scale-110";
const SELECTED = "ring-2 ring-foreground/60 ring-offset-2 ring-offset-island";

/** The 12 account colors and a free one (docs/UI_SPEC.md §2.2). */
export function ColorPicker({
  value,
  onChange,
}: {
  value: AccountColor;
  onChange: (c: AccountColor) => void;
}) {
  return (
    <div role="group" aria-label="Colore dell'account" className="flex flex-wrap gap-1.5">
      {ACCOUNT_PALETTE.map((p) => {
        const id: AccountColor = `palette:${p.id}`;
        const selected = value === id;
        return (
          <button
            key={p.id}
            type="button"
            aria-pressed={selected}
            aria-label={p.name}
            title={p.name}
            onClick={() => onChange(id)}
            className={cn(SWATCH, selected && SELECTED)}
            style={{ background: accountColorCss(id) }}
          >
            {selected && (
              <Check className="size-3.5" strokeWidth={3} style={{ color: accountInkCss(id) }} />
            )}
          </button>
        );
      })}
      <CustomColor value={value} onChange={onChange} />
    </div>
  );
}

/** Any color, kept within a lightness that reads on both themes. */
function CustomColor({
  value,
  onChange,
}: {
  value: AccountColor;
  onChange: (c: AccountColor) => void;
}) {
  const saved = parseCustomColor(value);
  const [draft, setDraft] = useState<Oklch>(saved ?? { l: 0.64, c: 0.14, h: 210 });
  const [hex, setHex] = useState<string | null>(null);
  const css = ({ l, c, h }: Oklch) => `oklch(${l} ${c} ${h})`;

  const commit = (color: Oklch) => {
    const stored = customColor(color);
    setDraft(parseCustomColor(stored)!);
    setHex(null);
    onChange(stored);
  };
  const typed = hex === null ? null : hexToOklch(hex);

  const channel = (
    label: string,
    key: keyof Oklch,
    [min, max]: [number, number],
    step: number,
    track: string,
  ) => (
    <label className="flex flex-col gap-1.5 text-xs text-muted-foreground">
      {label}
      <div className="rounded-full p-1" style={{ background: track }}>
        <Slider
          aria-label={label}
          min={min}
          max={max}
          step={step}
          value={[draft[key]]}
          onValueChange={([v]) => v !== undefined && setDraft({ ...draft, [key]: v })}
          onValueCommit={([v]) => v !== undefined && commit({ ...draft, [key]: v })}
          className="**:data-[slot=slider-range]:bg-transparent **:data-[slot=slider-track]:bg-transparent"
        />
      </div>
    </label>
  );

  return (
    <Popover>
      <PopoverTrigger asChild>
        <button
          type="button"
          aria-pressed={saved !== null}
          aria-label="Colore personalizzato"
          title="Colore personalizzato"
          className={cn(SWATCH, saved && SELECTED)}
          style={{
            background: saved
              ? accountColorCss(value)
              : "conic-gradient(in oklch longer hue, oklch(0.68 0.14 0), oklch(0.68 0.14 360))",
          }}
        >
          {saved ? <Check className="size-3.5" strokeWidth={3} /> : <Pipette className="size-3" />}
        </button>
      </PopoverTrigger>
      <PopoverContent className="flex w-64 flex-col gap-3.5" align="start">
        {channel(
          "Tinta",
          "h",
          [0, 360],
          1,
          `linear-gradient(to right, ${[0, 60, 120, 180, 240, 300, 360]
            .map((h) => css({ ...draft, c: 0.14, h }))
            .join(", ")})`,
        )}
        {channel(
          "Saturazione",
          "c",
          CUSTOM_C,
          0.005,
          `linear-gradient(to right, ${css({ ...draft, c: 0 })}, ${css({ ...draft, c: CUSTOM_C[1] })})`,
        )}
        {channel(
          "Luminosità",
          "l",
          CUSTOM_L,
          0.01,
          `linear-gradient(to right, ${css({ ...draft, l: CUSTOM_L[0] })}, ${css({ ...draft, l: CUSTOM_L[1] })})`,
        )}
        <div className="flex items-center gap-2">
          <span
            aria-hidden
            className="size-8 shrink-0 rounded-full"
            style={{ background: css(typed ?? draft) }}
          />
          <Input
            aria-label="Codice esadecimale"
            aria-invalid={hex !== null && !typed}
            spellCheck={false}
            className="h-8 font-mono text-xs"
            value={hex ?? oklchToHex(draft)}
            onChange={(e) => setHex(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && typed && commit(typed)}
            onBlur={() => (typed ? commit(typed) : setHex(null))}
          />
        </div>
      </PopoverContent>
    </Popover>
  );
}
