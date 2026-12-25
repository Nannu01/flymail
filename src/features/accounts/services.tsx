/** What to use of an account: mail, calendars, contacts. */
import { BookUser, CalendarDays, Check, Mail } from "lucide-react";

import type { Services } from "@/lib/bindings";
import { cn } from "@/lib/utils";

const SERVICES = [
  { id: "mail", label: "Posta", icon: Mail },
  { id: "calendar", label: "Calendari", icon: CalendarDays },
  { id: "contacts", label: "Contatti", icon: BookUser },
] as const;

export type Service = (typeof SERVICES)[number]["id"];

export function ServicePicker({
  value,
  onChange,
  disabled = false,
  missing = [],
}: {
  value: Services;
  /** `service` is the one that was pressed. */
  onChange: (next: Services, service: Service) => void;
  disabled?: boolean;
  /** Services the provider's address is still needed for. */
  missing?: Service[];
}) {
  return (
    <div role="group" aria-label="Che cosa usare" className="flex flex-wrap gap-1.5">
      {SERVICES.map(({ id, label, icon: Icon }) => {
        const absent = missing.includes(id);
        const on = value[id] && !absent;
        // At least one stays on.
        const last =
          on && SERVICES.every((s) => s.id === id || !value[s.id] || missing.includes(s.id));
        return (
          <button
            key={id}
            type="button"
            aria-pressed={on}
            disabled={disabled || last}
            title={
              last
                ? "Almeno una cosa resta attiva"
                : absent
                  ? `Aggiungi il server: ${label.toLowerCase()}`
                  : undefined
            }
            onClick={() => onChange({ ...value, [id]: !on }, id)}
            className={cn(
              "flex h-8 items-center gap-1.5 rounded-full border px-3 text-xs font-medium transition-colors disabled:cursor-default",
              on
                ? "border-primary/40 bg-primary/10 text-foreground"
                : "text-muted-foreground hover:bg-hover hover:text-foreground",
            )}
          >
            <Icon className={cn("size-3.5", on && "text-primary")} strokeWidth={1.75} />
            {label}
            {on ? <Check className="size-3 text-primary" /> : absent && <span>…</span>}
          </button>
        );
      })}
    </div>
  );
}
