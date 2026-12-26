import type { LucideIcon } from "lucide-react";

import { Label } from "@/components/ui/label";

import { hiddenHere } from "./settings-index";

/** One setting: label and hint on the left, control on the right. */
export function Row({
  icon: Icon,
  label,
  hint,
  htmlFor,
  children,
}: {
  icon?: LucideIcon;
  label: string;
  hint?: string;
  htmlFor?: string;
  children: React.ReactNode;
}) {
  if (hiddenHere(label)) return null;
  return (
    <div
      data-setting={label}
      className="flex items-center justify-between gap-6 border-b py-3.5 last:border-b-0 phone:flex-wrap phone:gap-x-4 phone:gap-y-2.5"
    >
      {Icon && (
        <Icon className="-mr-2.5 size-4 shrink-0 text-muted-foreground" strokeWidth={1.75} />
      )}
      <div className="mr-auto min-w-0 phone:flex-[1_1_52%]">
        <Label htmlFor={htmlFor} className="text-sm font-medium">
          {label}
        </Label>
        {hint && <p className="mt-0.5 text-xs text-muted-foreground">{hint}</p>}
      </div>
      <div className="shrink-0 phone:max-w-full">{children}</div>
    </div>
  );
}
