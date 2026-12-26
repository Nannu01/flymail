/** Which kinds of mail something is about: at least one, unless "Nessuno" can be chosen. */
import { BellOff, Inbox, type LucideIcon } from "lucide-react";

import { CATEGORY_INFO, CATEGORY_ORDER } from "@/features/mail/categories";
import type { Category } from "@/lib/bindings";
import { cn } from "@/lib/utils";

type Extra = { on: boolean; choose: () => void };

const CHIP =
  "flex h-8 items-center gap-1.5 rounded-full border px-3 text-xs text-muted-foreground transition-colors hover:bg-hover aria-pressed:border-primary/40 aria-pressed:bg-selection aria-pressed:text-foreground";

export function CategoryChoice({
  label,
  value,
  onChange,
  all,
  none,
}: {
  label: string;
  value: Category[];
  onChange: (v: Category[]) => void;
  /** "Tutto" and "Nessuno", instead of some categories. */
  all?: Extra;
  none?: Extra;
}) {
  const extra = ({ on, choose }: Extra, text: string, Icon: LucideIcon) => (
    <button type="button" aria-pressed={on} onClick={choose} className={CHIP}>
      <Icon className={cn("size-3.5", on && "text-primary")} strokeWidth={2} /> {text}
    </button>
  );
  return (
    <div
      role="group"
      aria-label={label}
      className="flex max-w-[19rem] flex-wrap justify-end gap-1.5 phone:max-w-none phone:justify-start"
    >
      {all && extra(all, "Tutto", Inbox)}
      {CATEGORY_ORDER.map((c) => {
        const { label, icon: Icon, tone } = CATEGORY_INFO[c];
        const on = value.includes(c);
        return (
          <button
            key={c}
            type="button"
            aria-pressed={on}
            // The last one stays: without any there would be nothing to show.
            disabled={on && value.length === 1 && !none}
            onClick={() =>
              onChange(CATEGORY_ORDER.filter((x) => (x === c ? !on : value.includes(x))))
            }
            className={CHIP}
          >
            <Icon className={cn("size-3.5", on && tone)} strokeWidth={2} /> {label}
          </button>
        );
      })}
      {none && extra(none, "Nessuno", BellOff)}
    </div>
  );
}
