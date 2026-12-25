/** Which kinds of mail something is about: at least one. */
import { CATEGORY_INFO, CATEGORY_ORDER } from "@/features/mail/categories";
import type { Category } from "@/lib/bindings";
import { cn } from "@/lib/utils";

export function CategoryChoice({
  label,
  value,
  onChange,
}: {
  label: string;
  value: Category[];
  onChange: (v: Category[]) => void;
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className="flex max-w-[19rem] flex-wrap justify-end gap-1.5"
    >
      {CATEGORY_ORDER.map((c) => {
        const { label, icon: Icon, tone } = CATEGORY_INFO[c];
        const on = value.includes(c);
        return (
          <button
            key={c}
            type="button"
            aria-pressed={on}
            // The last one stays: without any there would be nothing to show.
            disabled={on && value.length === 1}
            onClick={() =>
              onChange(CATEGORY_ORDER.filter((x) => (x === c ? !on : value.includes(x))))
            }
            className="flex h-8 items-center gap-1.5 rounded-full border px-3 text-xs text-muted-foreground transition-colors hover:bg-hover aria-pressed:border-primary/40 aria-pressed:bg-selection aria-pressed:text-foreground"
          >
            <Icon className={cn("size-3.5", on && tone)} strokeWidth={2} /> {label}
          </button>
        );
      })}
    </div>
  );
}
