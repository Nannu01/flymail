/**
 * The search of the mail, in the window of ⌘K and ⌘J (docs/UI_SPEC.md §13): messages come while
 * one writes, the kinds of cards are one click away, and the AI writes the search only when asked.
 */
import { useMutation } from "@tanstack/react-query";
import {
  ArrowLeft,
  ArrowUp,
  CornerDownLeft,
  History,
  ListFilter,
  Loader2,
  Paperclip,
  Rows3,
  Search,
  SearchX,
  Star,
  X,
} from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useDeferredValue, useEffect, useRef, useState } from "react";

import { SenderAvatar } from "@/components/mail/sender-avatar";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { useAi } from "@/features/ai/data";
import { AiGate, Problem } from "@/features/ai/gate";
import { AiIcon } from "@/features/ai/spark";
import { useSearch } from "@/features/mail/data";
import { Filters } from "@/features/mail/search-bar";
import {
  forgetSearch,
  recentSearches,
  rememberSearch,
  takeTokens,
  toggleToken,
} from "@/features/mail/search-tokens";
import { useMail } from "@/features/mail/store";
import type { ThreadSummary } from "@/features/mail/types";
import { listDate } from "@/lib/format";
import { isMac, isPhone } from "@/lib/platform";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { SearchFilters } from "./search-filters";

const MOD = isMac ? "⌘" : "Ctrl";

export function MailSearch({
  initial,
  onBack,
  onClose,
}: {
  initial: string;
  onBack: () => void;
  onClose: () => void;
}) {
  const ai = useAi();
  const [begun] = useState(() => takeTokens(initial));
  const [text, setText] = useState(begun.words);
  const [tokens, setTokens] = useState(begun.tokens);
  const [recent, setRecent] = useState(recentSearches);
  /** Moved with the arrows; the first one otherwise. */
  const [picked, setPicked] = useState(0);
  const [gate, setGate] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);

  const written = useMutation({ mutationFn: api.ai.search });
  const asked = written.data;
  const own = [...tokens, text.trim()].filter(Boolean).join(" ");
  const query = asked ? [...tokens, asked.query].join(" ") : own;
  const { threads, filters, ignored, isLoading, hasNextPage, fetchNextPage, isFetchingNextPage } =
    useSearch(useDeferredValue(query));
  const empty = query === "";
  const at = Math.min(picked, Math.max(0, threads.length - 1));

  const change = (next: { text?: string; tokens?: string[] }) => {
    if (next.text !== undefined) setText(next.text);
    if (next.tokens) setTokens(next.tokens);
    setPicked(0);
    setGate(false);
    // Other words are another search.
    if (next.text !== undefined) written.reset();
  };
  const press = (token: string) => {
    change({ tokens: toggleToken(tokens, token) });
    if (!isPhone) input.current?.focus();
  };
  const askAi = () => {
    if (!text.trim() || written.isPending) return;
    if (!ai.ready) return setGate(true);
    setPicked(0);
    written.mutate(text.trim());
  };
  const open = (t: ThreadSummary) => {
    rememberSearch(own);
    onClose();
    const mail = useMail.getState();
    mail.setSection("mail");
    mail.select(t.id);
  };
  const showAll = () => {
    rememberSearch(own);
    onClose();
    const mail = useMail.getState();
    mail.setSection("mail");
    mail.select(null);
    mail.setSearch(query);
  };

  // The user has just agreed: what they asked for goes on.
  const { mutate, isIdle } = written;
  const go = gate && ai.ready && isIdle;
  useEffect(() => {
    if (!go) return;
    mutate(text.trim());
    input.current?.focus();
  }, [go, mutate, text]);

  useEffect(() => {
    list.current?.querySelector(`[data-at="${at}"]`)?.scrollIntoView?.({ block: "nearest" });
  }, [at]);

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.nativeEvent.isComposing) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const next = at + (e.key === "ArrowDown" ? 1 : -1);
      setPicked(Math.max(0, Math.min(threads.length - 1, next)));
      if (next >= threads.length - 5 && hasNextPage && !isFetchingNextPage) void fetchNextPage();
    } else if (e.key === "Backspace" && text === "") {
      e.preventDefault();
      if (tokens.length > 0) change({ tokens: tokens.slice(0, -1) });
      else onBack();
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (e.metaKey || e.ctrlKey) askAi();
      else if (e.shiftKey) {
        if (!empty) showAll();
      } else if (threads[at]) open(threads[at]);
      // Nothing with those words: maybe somebody who understands them.
      else if (!isLoading && ai.shown) askAi();
    }
  };

  return (
    <div className="flex max-h-[min(680px,76vh)] min-h-0 flex-col phone:h-full phone:max-h-none">
      <div className="flex items-center gap-3 px-4 pt-3.5 pb-3">
        <button
          type="button"
          aria-label={isPhone ? "Chiudi la ricerca" : "Torna ai comandi"}
          title={isPhone ? undefined : "Torna ai comandi"}
          onClick={isPhone ? onClose : onBack}
          className="flex size-8 shrink-0 items-center justify-center rounded-xl bg-primary text-primary-foreground shadow-[0_6px_16px_-6px_var(--primary)]"
        >
          {isLoading && !empty ? (
            <Loader2 className="size-4.5 animate-spin" />
          ) : isPhone ? (
            <ArrowLeft className="size-4.5" strokeWidth={2.3} />
          ) : (
            <Search className="size-4.5" strokeWidth={2.3} />
          )}
        </button>
        <input
          ref={input}
          autoFocus
          type="text"
          role="searchbox"
          enterKeyHint="search"
          aria-label="Cerca nella posta"
          placeholder={isPhone ? "Cerca nella posta…" : "Cerca nella posta, anche con parole tue…"}
          spellCheck={false}
          autoCorrect="off"
          autoCapitalize="off"
          value={text}
          onChange={(e) => change({ text: e.target.value })}
          onKeyDown={onKeyDown}
          className="h-9 min-w-0 flex-1 bg-transparent text-base outline-none placeholder:text-muted-foreground"
        />
        {(text || tokens.length > 0) && (
          <Button
            variant="ghost"
            size="icon-xs"
            className="text-muted-foreground"
            aria-label="Svuota"
            title="Svuota"
            onClick={() => {
              change({ text: "", tokens: [] });
              input.current?.focus();
            }}
          >
            <X />
          </Button>
        )}
      </div>

      <SearchFilters tokens={tokens} roomy={empty} onPress={press} />

      <div ref={list} className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-1.5">
        {ai.shown && text.trim() !== "" && (
          <AskRow
            text={text.trim()}
            busy={written.isPending}
            meaning={asked?.meaning ?? null}
            query={asked?.query ?? null}
            onAsk={askAi}
            onUndo={() => {
              setGate(false);
              written.reset();
              input.current?.focus();
            }}
          />
        )}
        {gate && !ai.ready && (
          <div className="px-3 py-3">
            <AiGate ai={ai}>{null}</AiGate>
          </div>
        )}
        {written.isError && (
          <div className="px-3 py-3">
            <Problem error={written.error} ai={ai} onRetry={askAi} />
          </div>
        )}
        {empty ? (
          <Recent
            all={recent}
            onPick={(q) => {
              const { words, tokens: t } = takeTokens(q);
              change({ text: words, tokens: t });
              input.current?.focus();
            }}
            onForget={(q) => {
              forgetSearch(q);
              setRecent(recentSearches());
            }}
          />
        ) : (
          <>
            {(filters.length > tokens.length || ignored.length > 0) && !asked && (
              <div className="px-2 pt-1 pb-2">
                <Filters
                  value={text}
                  onChange={(v) => change({ text: v })}
                  filters={filters.filter((f) => !tokens.includes(f.raw))}
                  ignored={ignored}
                />
              </div>
            )}
            {threads.length === 0 && !isLoading && !written.isPending && !gate ? (
              <div className="flex flex-col items-center gap-2 px-6 py-9 text-center text-sm text-muted-foreground">
                <SearchX className="size-8" strokeWidth={1.2} />
                {ai.shown && !asked && text.trim()
                  ? "Nessun messaggio con queste parole. L'AI può provare a capire che cosa cerchi."
                  : "Nessun messaggio trovato."}
              </div>
            ) : (
              <ul aria-label="Messaggi trovati" className="flex flex-col">
                {threads.map((t, i) => (
                  <li key={t.id}>
                    <Result
                      thread={t}
                      at={i}
                      picked={i === at}
                      onPoint={() => setPicked(i)}
                      onOpen={() => open(t)}
                    />
                  </li>
                ))}
              </ul>
            )}
            {hasNextPage && (
              <Button
                variant="ghost"
                size="sm"
                className="mx-auto my-1 flex text-muted-foreground"
                disabled={isFetchingNextPage}
                onClick={() => void fetchNextPage()}
              >
                {isFetchingNextPage && <Loader2 className="animate-spin" />} Altri messaggi
              </Button>
            )}
          </>
        )}
      </div>

      <footer className="flex min-h-10 shrink-0 items-center gap-4 border-t px-4 py-1.5 text-2xs text-muted-foreground phone:justify-center">
        {!isPhone && (
          <>
            <span className="flex items-center gap-1.5">
              <Kbd>↑</Kbd>
              <Kbd>↓</Kbd> scegli
            </span>
            <span className="flex items-center gap-1.5">
              <Kbd>
                <CornerDownLeft className="size-3" />
              </Kbd>
              apri
            </span>
            {ai.shown && (
              <span className="flex items-center gap-1.5">
                <Kbd>{MOD}</Kbd>
                <Kbd>
                  <CornerDownLeft className="size-3" />
                </Kbd>
                cerca con l'AI
              </span>
            )}
          </>
        )}
        <Button
          variant="ghost"
          size="xs"
          className="ml-auto phone:ml-0"
          disabled={empty || threads.length === 0}
          title={isPhone ? undefined : "Mostra tutti nella lista (⇧ Invio)"}
          onClick={showAll}
        >
          <Rows3 /> Mostra tutti nella lista
        </Button>
      </footer>
    </div>
  );
}

/** What the AI can do with these words, or how it has understood them. */
function AskRow({
  text,
  busy,
  meaning,
  query,
  onAsk,
  onUndo,
}: {
  text: string;
  busy: boolean;
  meaning: string | null;
  query: string | null;
  onAsk: () => void;
  onUndo: () => void;
}) {
  return (
    <AnimatePresence mode="wait" initial={false}>
      {query !== null ? (
        <motion.div
          key="done"
          initial={{ opacity: 0, y: -4 }}
          animate={{ opacity: 1, y: 0 }}
          className="ai-soft mb-1 flex items-center gap-3 rounded-xl px-2.5 py-2 text-sm"
        >
          <AiIcon className="size-5" />
          <span className="min-w-0 flex-1">
            <span className="block truncate font-medium">{meaning || "Ricerca dell'AI"}</span>
            <span className="block truncate font-mono text-2xs text-muted-foreground select-text">
              {query}
            </span>
          </span>
          <Button variant="ghost" size="xs" onClick={onUndo}>
            <X /> Togli
          </Button>
        </motion.div>
      ) : (
        <motion.button
          key="ask"
          type="button"
          initial={false}
          data-busy={busy}
          disabled={busy}
          onClick={onAsk}
          className="ai-soft ai-shine mb-1 flex w-full items-center gap-3 rounded-xl px-2.5 py-2 text-left text-sm outline-none hover:brightness-105 focus-visible:ring-2 focus-visible:ring-ai/40"
        >
          <AiIcon busy={busy} className="size-5" />
          <span className="min-w-0 flex-1 truncate">
            <span className="ai-text font-semibold">
              {busy ? "Capisco che cosa cerchi…" : "Cerca con l'AI"}
            </span>{" "}
            {!busy && <span className="text-muted-foreground">«{text}»</span>}
          </span>
          {!busy && (
            <span className="ai-fill flex size-6 shrink-0 items-center justify-center rounded-full">
              <ArrowUp className="size-3.5" />
            </span>
          )}
        </motion.button>
      )}
    </AnimatePresence>
  );
}

function Result({
  thread: t,
  at,
  picked,
  onPoint,
  onOpen,
}: {
  thread: ThreadSummary;
  at: number;
  picked: boolean;
  onPoint: () => void;
  onOpen: () => void;
}) {
  const people = t.participants.map((p) => p.name).join(", ");
  return (
    <button
      type="button"
      data-at={at}
      aria-current={picked && !isPhone ? "true" : undefined}
      onMouseMove={picked ? undefined : onPoint}
      onClick={onOpen}
      className={cn(
        "flex w-full items-center gap-3 rounded-xl px-2.5 py-2 text-left outline-none",
        picked && !isPhone && "bg-selection",
      )}
    >
      <SenderAvatar person={t.participants[0] ?? { name: "", email: "" }} size={34} />
      <span className="min-w-0 flex-1">
        <span className="flex items-baseline gap-2">
          <span className={cn("min-w-0 truncate text-sm", t.unread ? "font-semibold" : "")}>
            {people}
          </span>
          {t.starred && <Star className="size-3 shrink-0 fill-warning text-warning" />}
          {t.attachmentCount > 0 && <Paperclip className="size-3 shrink-0 text-muted-foreground" />}
          <span className="ml-auto shrink-0 text-2xs text-muted-foreground tabular">
            {listDate(t.lastMessageAt)}
          </span>
        </span>
        <span className="block truncate text-[13px] leading-5">{t.subject}</span>
        <span className="block truncate text-xs leading-4 text-muted-foreground">{t.snippet}</span>
      </span>
    </button>
  );
}

function Recent({
  all,
  onPick,
  onForget,
}: {
  all: string[];
  onPick: (q: string) => void;
  onForget: (q: string) => void;
}) {
  if (all.length === 0)
    return (
      <p className="flex items-center justify-center gap-2 px-6 py-8 text-center text-sm text-muted-foreground">
        <ListFilter className="size-4 shrink-0" /> Scrivi, o scegli un filtro qui sopra.
      </p>
    );
  return (
    <ul aria-label="Ricerche recenti" className="flex flex-col gap-0.5">
      {all.map((q, i) => (
        <motion.li
          key={q}
          className="group/recent relative"
          initial={{ opacity: 0, x: -10 }}
          animate={{ opacity: 1, x: 0 }}
          transition={{ delay: 0.03 + i * 0.03 }}
        >
          <button
            type="button"
            onClick={() => onPick(q)}
            className="flex w-full items-center gap-3 rounded-lg px-2.5 py-2 pr-9 text-left text-sm hover:bg-hover"
          >
            <History className="size-4 shrink-0 text-primary" />
            <span className="min-w-0 truncate">{q}</span>
          </button>
          <button
            type="button"
            aria-label={`Dimentica «${q}»`}
            title="Dimentica"
            onClick={() => onForget(q)}
            className="absolute top-1/2 right-1.5 -translate-y-1/2 rounded-md p-1 text-muted-foreground opacity-0 group-hover/recent:opacity-100 hover:bg-hover hover:text-foreground focus-visible:opacity-100 phone:opacity-60"
          >
            <X className="size-3.5" />
          </button>
        </motion.li>
      ))}
    </ul>
  );
}
