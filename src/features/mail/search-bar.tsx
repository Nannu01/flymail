/** What the list is showing the results of (docs/UI_SPEC.md §13); it is written in its window. */
import { Search, TriangleAlert, X } from "lucide-react";

import type { SearchFilter } from "@/lib/bindings";
import { cn } from "@/lib/utils";

import { removeToken } from "./search-text";
import { useMail } from "./store";

export function SearchBar({
  value,
  onChange,
  filters,
  ignored,
}: {
  value: string;
  onChange: (v: string | null) => void;
  filters: SearchFilter[];
  ignored: string[];
}) {
  const setCommander = useMail((s) => s.setCommander);
  return (
    <div className="flex flex-col gap-2">
      <div className="flex h-9 items-center rounded-full border border-primary/35 bg-canvas/60 pr-1.5 phone:h-11">
        <button
          type="button"
          aria-label={`Cambia la ricerca: ${value}`}
          title="Cambia la ricerca"
          onClick={() => setCommander(true, value, "search")}
          className="flex h-full min-w-0 flex-1 items-center gap-2 rounded-l-full pl-3 text-left text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring/40"
        >
          <Search className="size-4 shrink-0 text-primary" strokeWidth={2.1} />
          <span className="truncate">{value || "Cerca in tutta la posta…"}</span>
        </button>
        <button
          type="button"
          aria-label="Chiudi la ricerca"
          title="Chiudi la ricerca"
          onClick={() => onChange(null)}
          className="rounded-full p-1 text-muted-foreground hover:bg-hover hover:text-foreground"
        >
          <X className="size-4" />
        </button>
      </div>
      {(filters.length > 0 || ignored.length > 0) && (
        <Filters value={value} onChange={onChange} filters={filters} ignored={ignored} />
      )}
    </div>
  );
}

/** The operators understood, each with its × ; and the ones that make no sense. */
export function Filters({
  value,
  onChange,
  filters,
  ignored,
}: {
  value: string;
  onChange: (v: string) => void;
  filters: SearchFilter[];
  ignored: string[];
}) {
  // While typing an operator (`da:`) its value is still missing: not a mistake yet.
  const mistakes = ignored.filter((t) => !t.endsWith(":"));
  return (
    <div className="flex flex-wrap gap-1">
      {filters.map((f, i) => (
        <button
          key={`${f.raw}-${i}`}
          onClick={() => onChange(removeToken(value, f.raw))}
          aria-label={`Togli il filtro ${f.raw}`}
          className={cn(
            "flex h-6 items-center gap-1 rounded-full bg-selection px-2 text-xs",
            f.negated && "line-through decoration-muted-foreground",
          )}
        >
          <span className="text-muted-foreground">{f.operator}</span>
          <span className="font-medium">{f.value}</span>
          <X className="size-3 text-muted-foreground" />
        </button>
      ))}
      {mistakes.map((t) => (
        <span
          key={t}
          title="Valore non riconosciuto: la ricerca lo ignora"
          className="flex h-6 items-center gap-1 rounded-full border border-warning/60 px-2 text-xs"
        >
          <TriangleAlert className="size-3" /> {t}
        </span>
      ))}
    </div>
  );
}
