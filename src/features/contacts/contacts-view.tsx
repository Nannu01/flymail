/** Contacts of every account in one list (docs/UI_SPEC.md §11). */
import { useVirtualizer } from "@tanstack/react-virtual";
import { ArrowLeft, BookUser, Search, UserPlus, X } from "lucide-react";
import { useDeferredValue, useEffect, useMemo, useRef } from "react";

import { SenderAvatar } from "@/components/mail/sender-avatar";
import { Button } from "@/components/ui/button";
import { ResizableHandle, ResizablePanel, ResizablePanelGroup } from "@/components/ui/resizable";
import { Problems } from "@/features/calendar/problems";
import { useAccounts } from "@/features/mail/data";
import { accountColorCss } from "@/lib/colors";
import { MenuButton } from "@/features/phone/menu-button";
import { PhonePage } from "@/features/phone/page";
import { isPhone } from "@/lib/platform";
import { cn } from "@/lib/utils";

import { ContactDetail } from "./contact-detail";
import { ContactForm } from "./contact-form";
import { useBooks, useContactsUi, usePeople } from "./data";
import { searchPeople, type PersonCard } from "./people";
import { pictureOf } from "./picture";

const LETTERS = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ#"];
const ROW = isPhone ? 62 : 52;
const HEADER = 28;

export function ContactsSection() {
  const { people, isLoading } = usePeople();
  const { selected, editing, query, book, select, edit, setQuery } = useContactsUi();
  const books = useBooks();
  const text = useDeferredValue(query);
  const shown = useMemo(
    () =>
      searchPeople(
        book === null ? people : people.filter((p) => p.cards.some((c) => c.bookId === book)),
        text,
      ),
    [people, book, text],
  );
  const person = people.find((p) => p.cards.some((c) => c.id === selected));
  const canAdd = books.some((b) => !b.readOnly);

  const list = (
    <section
      aria-label="Contatti"
      className="flex h-full flex-col overflow-hidden rounded-island border surface shadow-island"
    >
      <header data-tauri-drag-region className="flex items-center gap-2 px-4 pt-3 pb-2 phone:pt-2">
        <MenuButton />
        <h1
          data-tauri-drag-region
          className="mr-auto min-w-0 truncate font-display text-xl font-semibold tracking-tight phone:leading-6"
        >
          {book === null ? "Contatti" : (books.find((b) => b.id === book)?.name ?? "Contatti")}
          <span className="ml-2 font-sans text-xs font-normal text-muted-foreground tabular phone:ml-0 phone:block phone:leading-4">
            {shown.length.toLocaleString("it-IT")}
            {isPhone && (shown.length === 1 ? " contatto" : " contatti")}
          </span>
        </h1>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Nuovo contatto"
          title="Nuovo contatto"
          className="phone:hidden"
          disabled={!canAdd}
          onClick={() => edit({ id: null })}
        >
          <UserPlus />
        </Button>
      </header>
      <div className="px-3 pb-2">
        <label className="flex h-8 items-center gap-2 phone:h-11 rounded-lg bg-hover px-2.5 focus-within:ring-2 focus-within:ring-ring/50">
          <Search className="size-4 shrink-0 text-muted-foreground" />
          <input
            data-contact-search
            aria-label="Cerca nei contatti"
            placeholder="Cerca nome, indirizzo, telefono…"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                if (query) setQuery("");
                else e.currentTarget.blur();
              } else if (e.key === "Enter" || e.key === "ArrowDown") {
                e.preventDefault();
                if (shown[0]) select(shown[0].id);
                document.querySelector<HTMLElement>("[data-contact-list]")?.focus();
              }
            }}
            className="min-w-0 flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground"
          />
          {query && (
            <button type="button" aria-label="Cancella" onClick={() => setQuery("")}>
              <X className="size-3.5 text-muted-foreground" />
            </button>
          )}
        </label>
      </div>
      <Problems what="contacts" />
      {shown.length === 0 ? (
        !isLoading && (
          <div className="flex flex-1 flex-col items-center justify-center gap-2 px-8 text-center text-sm text-muted-foreground">
            <BookUser className="size-9" strokeWidth={1.2} />
            {query
              ? "Nessun contatto corrisponde alla ricerca."
              : "Qui compariranno i contatti degli account Google e iCloud."}
          </div>
        )
      ) : (
        <List
          // Each search starts from the top.
          key={`${text}|${book}`}
          people={shown}
          grouped={text.trim() === ""}
          selected={person?.id ?? null}
          onSelect={select}
        />
      )}
    </section>
  );
  const detail = (
    <section
      aria-label="Dettaglio del contatto"
      className="h-full overflow-hidden rounded-island border surface shadow-island"
    >
      {editing ? (
        <ContactForm
          key={editing.id ?? "new"}
          contact={person?.cards.find((c) => c.id === editing.id) ?? null}
          start={editing}
          onDone={(id) => (id === null ? edit(null) : select(id))}
        />
      ) : person ? (
        <>
          {isPhone && (
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Torna ai contatti"
              className="absolute top-[calc(var(--inset-top)+0.5rem)] left-2 z-10 text-muted-foreground"
              onClick={() => select(null)}
            >
              <ArrowLeft />
            </Button>
          )}
          <ContactDetail key={person.id} person={person} />
        </>
      ) : (
        <div
          data-tauri-drag-region
          className="flex h-full flex-col items-center justify-center gap-3 text-sm text-muted-foreground"
        >
          <BookUser className="size-10" strokeWidth={1.1} />
          Scegli un contatto
        </div>
      )}
    </section>
  );

  if (isPhone)
    return (
      <>
        {list}
        <PhonePage
          open={editing !== null || person !== undefined}
          onBack={() => (editing ? edit(null) : select(null))}
        >
          {detail}
        </PhonePage>
      </>
    );
  return (
    <ResizablePanelGroup orientation="horizontal" className="h-full">
      <ResizablePanel id="contacts" defaultSize="360px" minSize="280px" maxSize="520px">
        {list}
      </ResizablePanel>
      <ResizableHandle className="w-2 bg-transparent after:hidden" />
      <ResizablePanel id="contact" minSize="340px">
        {detail}
      </ResizablePanel>
    </ResizablePanelGroup>
  );
}

type Item = { letter: string } | { person: PersonCard };

function List({
  people,
  grouped,
  selected,
  onSelect,
}: {
  people: PersonCard[];
  grouped: boolean;
  selected: number | null;
  onSelect: (id: number) => void;
}) {
  const { accounts } = useAccounts();
  const scroll = useRef<HTMLDivElement>(null);
  const { items, letters } = useMemo(() => {
    const items: Item[] = [];
    const letters = new Map<string, number>();
    for (const person of people) {
      if (grouped && !letters.has(person.letter)) {
        letters.set(person.letter, items.length);
        items.push({ letter: person.letter });
      }
      items.push({ person });
    }
    return { items, letters };
  }, [people, grouped]);
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => scroll.current,
    estimateSize: (i) => ("letter" in items[i]! ? HEADER : ROW),
    overscan: 10,
  });
  const reveal = (id: number, align: "auto" | "center" = "auto") => {
    const i = items.findIndex((x) => "person" in x && x.person.id === id);
    if (i >= 0) virtualizer.scrollToIndex(i, { align });
  };
  const opened = useRef(false);
  useEffect(() => {
    // Opened from elsewhere (the commander): show who was chosen.
    if (!opened.current && selected !== null) reveal(selected, "center");
    opened.current = true;
  });
  const move = (delta: number) => {
    const i = people.findIndex((p) => p.id === selected);
    const next = people[Math.max(0, Math.min(people.length - 1, i + delta))];
    if (!next) return;
    onSelect(next.id);
    reveal(next.id);
  };

  return (
    <div className="relative min-h-0 flex-1">
      <div
        ref={scroll}
        data-contact-list
        role="listbox"
        aria-label="Contatti"
        tabIndex={0}
        onKeyDown={(e) => {
          const step = { ArrowDown: 1, j: 1, ArrowUp: -1, k: -1, PageDown: 10, PageUp: -10 }[e.key];
          if (!step || e.metaKey || e.ctrlKey || e.altKey) return;
          e.preventDefault();
          move(step);
        }}
        className="h-full overflow-y-auto px-2 pb-2 outline-none phone:pb-20"
      >
        <div className="relative" style={{ height: virtualizer.getTotalSize() }}>
          {virtualizer.getVirtualItems().map((v) => {
            const item = items[v.index]!;
            const style = { transform: `translateY(${v.start}px)`, height: v.size };
            if ("letter" in item)
              return (
                <div
                  key={v.key}
                  className="absolute inset-x-0 top-0 flex items-end px-2 pb-1 text-xs font-semibold text-muted-foreground"
                  style={style}
                >
                  {item.letter}
                </div>
              );
            const p = item.person;
            return (
              <button
                key={v.key}
                type="button"
                role="option"
                aria-selected={p.id === selected}
                tabIndex={-1}
                onClick={() => onSelect(p.id)}
                className={cn(
                  "absolute inset-x-0 top-0 mr-4 flex items-center gap-3 rounded-lg px-2 text-left hover:bg-hover",
                  p.id === selected && "bg-selection hover:bg-selection",
                )}
                style={style}
              >
                <SenderAvatar
                  person={{ name: p.name, email: p.emails[0]?.value ?? p.name }}
                  picture={pictureOf(p)}
                  size={34}
                />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-medium">{p.name}</span>
                  <span className="block truncate text-xs text-muted-foreground">
                    {p.emails[0]?.value ?? p.phones[0]?.value ?? p.cards[0]!.fields.organization}
                  </span>
                </span>
                <span className="flex gap-1">
                  {[...new Set(p.cards.map((c) => c.accountId))].map((a) => {
                    const account = accounts.find((x) => x.id === a);
                    return (
                      account && (
                        <span
                          key={a}
                          title={account.label}
                          className="size-2 rounded-full"
                          style={{ background: accountColorCss(account.color) }}
                        />
                      )
                    );
                  })}
                </span>
              </button>
            );
          })}
        </div>
      </div>
      {grouped && (
        <nav
          aria-label="Indice alfabetico"
          className="absolute inset-y-1 right-0.5 flex w-4 flex-col items-center justify-center"
        >
          {LETTERS.map((l) => (
            <button
              key={l}
              type="button"
              tabIndex={-1}
              disabled={!letters.has(l)}
              aria-label={`Vai alla lettera ${l}`}
              onClick={() => virtualizer.scrollToIndex(letters.get(l)!, { align: "start" })}
              className="min-h-0 w-full flex-[0_1_18px] text-[10px] leading-none font-medium text-muted-foreground hover:text-primary disabled:opacity-30"
            >
              {l}
            </button>
          ))}
        </nav>
      )}
    </div>
  );
}
