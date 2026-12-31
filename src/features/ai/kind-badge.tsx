import type { LucideIcon } from "lucide-react";

import type { FoundKind_Serialize as Kind } from "@/lib/bindings";
import { cn } from "@/lib/utils";

import { KINDS } from "./found-data";

/** The icon of a kind, or of a group, on its color. */
export function KindBadge({
  className,
  ...of
}: { className?: string } & ({ kind: Kind } | { look: { icon: LucideIcon; hue: number } })) {
  const look = "kind" in of ? KINDS[of.kind] : of.look;
  const bright = "bright" in look && look.bright ? true : undefined;
  const Icon = look.icon;
  return (
    <span
      aria-hidden
      data-bright={bright}
      style={{ "--kind": look.hue } as React.CSSProperties}
      className={cn(
        "found-badge flex size-6 shrink-0 items-center justify-center rounded-lg",
        !bright && "text-white",
        className,
      )}
    >
      <Icon className="!size-[58%] !text-inherit" strokeWidth={2.1} />
    </span>
  );
}
