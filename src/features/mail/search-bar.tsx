/** Search field with operators (docs/UI_SPEC.md §13): recognized ones show as chips. */
import { Search, TriangleAlert, X } from "lucide-react";
import { useRef } from "react";

import type { SearchFilter } from "@/lib/bindings";
import { cn } from "@/lib/utils";

import { removeToken } from "./search-text";
import { useMail } from "./store";

const SUGGESTIONS: { insert: string; hint: string }[] = [
  { insert: "da:", hint: "mittente" },
  { insert: "a:", hint: "destinatario" },
  { insert: "oggetto:", hint: "oggetto" },
  { insert: "ha:allegato", hint: "con allegati" },
  { insert: "ha:pdf", hint: "con un PDF" },
  { insert: "is:nonletto", hint: "da leggere" },
  { insert: "in:inviati", hint: "cartella" },
  { insert: "newer_than:7d", hint: "ultimi 7 giorni" },
  { insert: "prima:2026-01-01", hint: "prima di una data" },
];

export function SearchBar({
  value,
  onChange,
  filters,
  ignored,
  onDown,
}: {
  value: string;
  onChange: (v: string | null) => void;
  filters: SearchFilter[];
  ignored: string[];
  /** Arrow down: moves to the first result. */
  onDown: () => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const select = useMail((s) => s.select);
  // While typing an operator (`da:`) its value is still missing: not a mistake yet.
  const mistakes = ignored.filter((t) => !t.endsWith(":"));

  return (
    <div className="flex flex-col gap-2">
      <div className="flex h-9 items-center gap-2 rounded-[10px] border bg-canvas/60 px-2.5 focus-within:ring-2 focus-within:ring-ring/40">
        <Search className="size-4 shrink-0 text-muted-foreground" strokeWidth={1.75} />
        <input
          ref={input}
          data-mail-search
          autoFocus
          type="text"
          role="searchbox"
          aria-label="Cerca nella posta"
          placeholder="Cerca in tutta la posta…"
          spellCheck={false}
          autoCorrect="off"
          autoCapitalize="off"
          value={value}
          onChange={(e) => onChange(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.stopPropagation();
              onChange(null);
            } else if (e.key === "ArrowDown") {
              e.preventDefault();
              select(null);
              onDown();
            }
          }}
          className="min-w-0 flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground"
        />
        <button
          aria-label="Chiudi la ricerca"
          onClick={() => onChange(null)}
          className="rounded p-0.5 text-muted-foreground hover:bg-hover hover:text-foreground"
        >
          <X className="size-4" />
        </button>
      </div>
      {value.trim() === "" ? (
        <div className="flex flex-wrap gap-1" aria-label="Operatori">
          {SUGGESTIONS.map((s) => (
            <button
              key={s.insert}
              onClick={() => {
                onChange(s.insert);
                input.current?.focus();
              }}
              title={s.hint}
              className="h-6 rounded-full border px-2 text-xs text-muted-foreground hover:bg-hover hover:text-foreground"
            >
              {s.insert} <span className="sr-only">{s.hint}</span>
            </button>
          ))}
        </div>
      ) : (
        (filters.length > 0 || mistakes.length > 0) && (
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
        )
      )}
    </div>
  );
}
