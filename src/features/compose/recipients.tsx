/** Recipient field: chips, suggestions, pasted lists (docs/UI_SPEC.md §8.3). */
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { X } from "lucide-react";
import { useDeferredValue, useId, useRef, useState } from "react";

import { SenderAvatar } from "@/components/mail/sender-avatar";
import { personOf } from "@/features/mail/types";
import { isPhone } from "@/lib/platform";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { addUnique, isEmail, parseAddresses, type Address } from "./addresses";
import { composeKeys } from "./data";

export function RecipientsField({
  label,
  value,
  onChange,
  autoFocus = false,
  children,
}: {
  label: string;
  value: Address[];
  onChange: (list: Address[]) => void;
  autoFocus?: boolean;
  children?: React.ReactNode;
}) {
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  const [text, setText] = useState("");
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const query = useDeferredValue(text.trim());
  const { data = [] } = useQuery({
    queryKey: composeKeys.addresses(query),
    queryFn: () => api.compose.suggest(query),
    enabled: query.length > 0,
    placeholderData: keepPreviousData,
    staleTime: 30_000,
  });
  const taken = new Set(value.map((a) => a.email.toLowerCase()));
  const suggestions =
    open && query ? data.filter((a) => !taken.has(a.email.toLowerCase())).slice(0, 6) : [];
  const chosen = suggestions[Math.min(active, suggestions.length - 1)];

  const add = (list: Address[], rest = "") => {
    if (list.length > 0) onChange(addUnique(value, list));
    setText(rest);
    setActive(0);
    setOpen(false);
  };
  /** Turns the typed text into recipients. What is not an address stays, to be corrected. */
  const commit = () => {
    if (!text.trim()) return;
    const { valid, invalid } = parseAddresses(text);
    add(valid, invalid.join(", "));
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.nativeEvent.isComposing) return;
    if (e.key === "ArrowDown" && suggestions.length > 0) {
      e.preventDefault();
      setActive((active + 1) % suggestions.length);
    } else if (e.key === "ArrowUp" && suggestions.length > 0) {
      e.preventDefault();
      setActive((active - 1 + suggestions.length) % suggestions.length);
    } else if (
      (e.key === "Enter" && !e.metaKey && !e.ctrlKey) ||
      (e.key === "Tab" && text.trim())
    ) {
      e.preventDefault();
      // A complete address wins over a suggestion that merely contains it.
      if (chosen && !isEmail(text.trim())) add([chosen]);
      else commit();
    } else if (e.key === "," || e.key === ";") {
      if (!text.trim()) e.preventDefault();
      else if (!text.includes('"') || (text.match(/"/g)?.length ?? 0) % 2 === 0) {
        e.preventDefault();
        commit();
      }
    } else if (e.key === "Backspace" && text === "" && value.length > 0) {
      onChange(value.slice(0, -1));
    } else if (e.key === "Escape" && suggestions.length > 0) {
      e.stopPropagation();
      setOpen(false);
    }
  };

  return (
    <div className="relative flex min-h-10 items-start gap-2 border-b px-4 py-1.5">
      <label htmlFor={id} className="w-14 shrink-0 pt-1 text-sm text-muted-foreground">
        {label}
      </label>
      <div
        className="flex min-w-0 flex-1 flex-wrap items-center gap-1"
        onClick={() => input.current?.focus()}
      >
        {value.map((a) => {
          const person = personOf(a);
          return (
            <span
              key={a.email}
              title={a.email}
              className="flex h-7 max-w-64 items-center gap-1.5 rounded-full border bg-hover pr-1 pl-0.5 text-sm"
            >
              <SenderAvatar person={person} size={22} />
              <span className="truncate">{person.name}</span>
              <button
                type="button"
                aria-label={`Togli ${person.name}`}
                onClick={(e) => {
                  e.stopPropagation();
                  onChange(value.filter((x) => x !== a));
                }}
                className="flex size-5 items-center justify-center rounded-full text-muted-foreground hover:bg-border hover:text-foreground"
              >
                <X className="size-3" />
              </button>
            </span>
          );
        })}
        <input
          ref={input}
          id={id}
          data-recipient
          value={text}
          autoFocus={autoFocus}
          autoComplete="off"
          autoCapitalize="none"
          inputMode={isPhone ? "email" : undefined}
          enterKeyHint="next"
          spellCheck={false}
          role="combobox"
          aria-expanded={suggestions.length > 0}
          aria-controls={`${id}-list`}
          aria-invalid={!open && text.trim() !== "" && !isEmail(text.trim())}
          onChange={(e) => {
            // The keyboard of a phone does not say which key it was.
            if (isPhone && /[^\s,;][,;]$/.test(e.target.value)) {
              const { valid, invalid } = parseAddresses(e.target.value);
              if (valid.length > 0) {
                add(valid, invalid.join(", "));
                return;
              }
            }
            setText(e.target.value);
            setOpen(true);
            setActive(0);
          }}
          onKeyDown={onKeyDown}
          onPaste={(e) => {
            const pasted = e.clipboardData.getData("text");
            if (!/[@].*[,;\n]|<.*@.*>/s.test(pasted)) return;
            e.preventDefault();
            const { valid, invalid } = parseAddresses(text + pasted);
            add(valid, invalid.join(", "));
          }}
          onBlur={commit}
          className={cn(
            "h-7 min-w-32 flex-1 bg-transparent text-sm outline-none aria-invalid:text-destructive",
            // On a phone it stays beside the names until there is something in it.
            text === "" && value.length > 0 && "phone:min-w-3",
          )}
        />
      </div>
      {children}
      {suggestions.length > 0 && (
        <div
          id={`${id}-list`}
          role="listbox"
          aria-label="Suggerimenti"
          className="absolute top-full left-16 z-20 w-80 phone:right-3 phone:left-3 phone:w-auto rounded-xl border bg-popover p-1 shadow-lg"
        >
          {suggestions.map((a, i) => (
            <button
              key={a.email}
              type="button"
              role="option"
              aria-selected={a === chosen}
              // Before the blur, which would commit the half-typed text.
              onMouseDown={(e) => {
                e.preventDefault();
                add([a]);
              }}
              onMouseEnter={() => setActive(i)}
              className={cn(
                "flex w-full items-center gap-2.5 rounded-lg px-2 py-1.5 text-left",
                a === chosen && "bg-hover",
              )}
            >
              <SenderAvatar person={personOf(a)} size={28} />
              <span className="min-w-0">
                <span className="block truncate text-sm">{personOf(a).name}</span>
                <span className="block truncate text-xs text-muted-foreground">{a.email}</span>
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
