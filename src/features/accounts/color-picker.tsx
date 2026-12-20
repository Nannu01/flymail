import { Check } from "lucide-react";

import { ACCOUNT_PALETTE, accountColorCss, type AccountColor } from "@/lib/colors";
import { cn } from "@/lib/utils";

/** The 12 account colors (docs/UI_SPEC.md §2.2). */
export function ColorPicker({
  value,
  onChange,
}: {
  value: AccountColor;
  onChange: (c: AccountColor) => void;
}) {
  return (
    <div role="radiogroup" aria-label="Colore dell'account" className="flex flex-wrap gap-1.5">
      {ACCOUNT_PALETTE.map((p) => {
        const id: AccountColor = `palette:${p.id}`;
        const selected = value === id;
        return (
          <button
            key={p.id}
            type="button"
            role="radio"
            aria-checked={selected}
            aria-label={p.name}
            title={p.name}
            onClick={() => onChange(id)}
            className={cn(
              "flex size-6 items-center justify-center rounded-full text-white transition-transform hover:scale-110",
              selected && "ring-2 ring-foreground/60 ring-offset-2 ring-offset-island",
            )}
            style={{ background: accountColorCss(id) }}
          >
            {selected && <Check className="size-3.5" strokeWidth={3} />}
          </button>
        );
      })}
    </div>
  );
}
