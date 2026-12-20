import { useVirtualizer } from "@tanstack/react-virtual";
import { Archive, CalendarCheck, Mail, MailOpen, Paperclip, Star, Trash2 } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef } from "react";

import { AccountDot } from "@/components/mail/account-mark";
import { AttachmentChip } from "@/components/mail/attachment";
import { SenderAvatar } from "@/components/mail/sender-avatar";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { Appearance } from "@/lib/settings-model";
import { accountColorCss } from "@/lib/colors";
import { listDate } from "@/lib/format";
import { useSettings } from "@/lib/settings";
import { cn } from "@/lib/utils";

import { threadsInFolder } from "./fake-data";
import { rowHeight } from "./row-height";
import { accounts, useFolders, useMail, type QuickFilter } from "./store";
import type { ThreadSummary } from "./types";

const accountById = new Map(accounts.map((a) => [a.id, a]));

export function ThreadList() {
  const { appearance } = useSettings();
  const allThreads = useMail((s) => s.threads);
  const folderId = useMail((s) => s.folderId);
  const filter = useMail((s) => s.filter);
  const setFilter = useMail((s) => s.setFilter);
  const selectedId = useMail((s) => s.selectedId);
  const select = useMail((s) => s.select);
  const folder = useFolders().find((f) => f.id === folderId);
  const multiAccount = folderId.startsWith("all:");

  const threads = useMemo(() => {
    const inFolder = threadsInFolder(allThreads, folderId);
    if (filter === "unread") return inFolder.filter((t) => t.unread);
    if (filter === "attachments") return inFolder.filter((t) => t.attachments.length > 0);
    return inFolder;
  }, [allThreads, folderId, filter]);

  const scrollRef = useRef<HTMLDivElement>(null);
  // The app does not use the React Compiler, so the virtualizer's unmemoizable API is fine.
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: threads.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: (i) => rowHeight(threads[i]!, appearance),
    overscan: 8,
    getItemKey: (i) => threads[i]!.id,
  });

  // Heights depend on settings: re-measure when they change.
  useEffect(() => {
    virtualizer.measure();
  }, [appearance.density, appearance.previewLines, appearance.showAttachmentChips, virtualizer]);

  const selectedIndex = threads.findIndex((t) => t.id === selectedId);

  const move = useCallback(
    (delta: number) => {
      if (threads.length === 0) return;
      const next = Math.max(
        0,
        Math.min(threads.length - 1, (selectedIndex < 0 ? -1 : selectedIndex) + delta),
      );
      select(threads[next]!.id);
      virtualizer.scrollToIndex(next, { align: "auto" });
    },
    [threads, selectedIndex, select, virtualizer],
  );

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.key === "j" || e.key === "ArrowDown") {
      e.preventDefault();
      move(1);
    } else if (e.key === "k" || e.key === "ArrowUp") {
      e.preventDefault();
      move(-1);
    } else if (e.key === "Escape") {
      select(null);
    }
  };

  const unreadCount = folder?.unread ?? 0;

  return (
    <section
      aria-label={folder?.name ?? "Messaggi"}
      className="flex h-full min-w-0 flex-col overflow-hidden rounded-island border bg-island shadow-island"
    >
      <header data-tauri-drag-region className="flex shrink-0 flex-col gap-2.5 px-4 pt-4 pb-3">
        <div data-tauri-drag-region className="flex items-baseline gap-2">
          <h1 className="truncate font-display text-xl font-semibold tracking-tight">
            {folder?.name ?? "Posta"}
          </h1>
          <span className="text-xs text-muted-foreground tabular">
            {unreadCount > 0
              ? `${unreadCount.toLocaleString("it-IT")} da leggere`
              : `${threads.length.toLocaleString("it-IT")} conversazioni`}
          </span>
        </div>
        <ToggleGroup
          type="single"
          size="sm"
          value={filter}
          onValueChange={(v) => v && setFilter(v as QuickFilter)}
          className="justify-start gap-1"
          aria-label="Filtro rapido"
        >
          <ToggleGroupItem value="all" className="h-7 rounded-full px-3 text-xs">
            Tutti
          </ToggleGroupItem>
          <ToggleGroupItem value="unread" className="h-7 rounded-full px-3 text-xs">
            Da leggere
          </ToggleGroupItem>
          <ToggleGroupItem value="attachments" className="h-7 rounded-full px-3 text-xs">
            <Paperclip className="size-3.5" /> Allegati
          </ToggleGroupItem>
        </ToggleGroup>
      </header>
      <div className="h-px shrink-0 bg-border" />

      <div
        ref={scrollRef}
        role="listbox"
        tabIndex={0}
        aria-label="Conversazioni"
        aria-activedescendant={selectedId !== null ? `thread-${selectedId}` : undefined}
        onKeyDown={onKeyDown}
        className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-1.5 py-1.5 outline-none"
      >
        {threads.length === 0 ? (
          <EmptyState filter={filter} />
        ) : (
          <div style={{ height: virtualizer.getTotalSize(), position: "relative" }}>
            {virtualizer.getVirtualItems().map((item) => {
              const t = threads[item.index]!;
              return (
                <div
                  key={item.key}
                  style={{
                    position: "absolute",
                    top: 0,
                    left: 0,
                    width: "100%",
                    height: item.size,
                    transform: `translateY(${item.start}px)`,
                  }}
                >
                  <ThreadRow
                    thread={t}
                    selected={t.id === selectedId}
                    showAccount={multiAccount}
                    appearance={appearance}
                  />
                </div>
              );
            })}
          </div>
        )}
      </div>
    </section>
  );
}

function EmptyState({ filter }: { filter: QuickFilter }) {
  return (
    <div className="flex h-full flex-col items-center justify-center gap-2 px-6 text-center text-muted-foreground">
      <MailOpen className="size-8" strokeWidth={1.25} />
      <p className="text-sm">
        {filter === "all"
          ? "Nessun messaggio qui. Goditi il silenzio."
          : "Nessun messaggio con questo filtro."}
      </p>
    </div>
  );
}

const ThreadRow = memo(function ThreadRow({
  thread: t,
  selected,
  showAccount,
  appearance,
}: {
  thread: ThreadSummary;
  selected: boolean;
  showAccount: boolean;
  appearance: Appearance;
}) {
  const select = useMail((s) => s.select);
  const account = accountById.get(t.accountId)!;
  const accountColor = accountColorCss(account.color);
  const indicator = showAccount ? appearance.accountIndicator : "none";
  const sender = t.participants[0]!;
  // One sender: full name. Several: first names, as in a conversation.
  const senders =
    t.participants.length === 1
      ? sender.name
      : t.participants.map((p) => (p.brand ? p.name : p.name.split(" ")[0])).join(", ");
  const compact = appearance.density === "compact";
  const showChips = appearance.showAttachmentChips && t.attachments.length > 0 && !compact;

  return (
    <div
      id={`thread-${t.id}`}
      role="option"
      aria-selected={selected}
      aria-label={[
        t.unread ? "Non letto" : null,
        senders,
        t.subject,
        listDate(t.lastMessageAt),
        showAccount ? account.label : null,
        t.attachments.length > 0 ? `${t.attachments.length} allegati` : null,
      ]
        .filter(Boolean)
        .join(", ")}
      onClick={() => select(t.id)}
      className={cn(
        "group relative flex h-full cursor-default gap-3 rounded-[10px] px-3 transition-colors",
        compact ? "items-center" : "py-2.5",
        selected ? "bg-selection" : "hover:bg-hover",
      )}
    >
      {indicator === "stripe" && (
        <span
          aria-hidden
          className="absolute top-2.5 bottom-2.5 left-0.5 w-[3px] rounded-full"
          style={{ background: accountColor }}
        />
      )}

      {appearance.showAvatars && (
        <div className={cn(!compact && "pt-0.5")}>
          <SenderAvatar
            person={sender}
            size={compact ? 24 : 36}
            className={
              indicator === "ring"
                ? "shadow-[0_0_0_2px_var(--island),0_0_0_4px_var(--ring-color)]"
                : undefined
            }
            style={
              indicator === "ring"
                ? ({ "--ring-color": accountColor } as React.CSSProperties)
                : undefined
            }
          />
        </div>
      )}

      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          {t.unread && (
            <span aria-label="Non letto" className="size-2 shrink-0 rounded-full bg-primary" />
          )}
          <span
            className={cn(
              "truncate text-sm",
              t.unread ? "font-semibold" : "font-medium text-foreground/85",
            )}
          >
            {senders}
          </span>
          {t.messageCount > 1 && (
            <span className="shrink-0 text-xs text-muted-foreground tabular">{t.messageCount}</span>
          )}
          {compact && (
            <span className="min-w-0 flex-1 truncate text-sm text-muted-foreground">
              <span className={cn(t.unread && "text-foreground")}>{t.subject}</span> — {t.snippet}
            </span>
          )}
          <span className="ml-auto flex shrink-0 items-center gap-1.5 pl-2 text-xs text-muted-foreground tabular group-hover:invisible">
            {t.starred && <Star className="size-3.5 fill-current text-warning" />}
            {indicator === "dot" && <AccountDot account={account} className="size-2" />}
            {listDate(t.lastMessageAt)}
          </span>
        </div>

        {!compact && (
          <>
            <div className="flex items-center gap-1.5">
              <span
                className={cn("truncate text-sm", t.unread ? "font-medium" : "text-foreground/80")}
              >
                {t.subject}
              </span>
              {t.attachments.length > 0 && !showChips && (
                <Paperclip className="size-3.5 shrink-0 text-muted-foreground" />
              )}
              {t.hasInvite && <CalendarCheck className="size-3.5 shrink-0 text-muted-foreground" />}
            </div>
            {appearance.previewLines > 0 && (
              <p
                className={cn(
                  "text-sm text-muted-foreground",
                  appearance.previewLines === 1 ? "truncate" : "line-clamp-2",
                )}
              >
                {t.snippet}
              </p>
            )}
            {showChips && (
              <div className="mt-1.5 flex items-center gap-1.5 overflow-hidden">
                {t.attachments.slice(0, 2).map((a, i) => (
                  <AttachmentChip key={i} attachment={a} />
                ))}
                {t.attachments.length > 2 && (
                  <span className="text-2xs text-muted-foreground">
                    +{t.attachments.length - 2}
                  </span>
                )}
              </div>
            )}
          </>
        )}
      </div>

      <RowActions thread={t} compact={compact} />
    </div>
  );
});

function RowActions({ thread: t, compact }: { thread: ThreadSummary; compact: boolean }) {
  const toggleRead = useMail((s) => s.toggleRead);
  const toggleStar = useMail((s) => s.toggleStar);
  const remove = useMail((s) => s.remove);
  const actions = [
    { label: "Archivia", icon: Archive, run: () => remove(t.id) },
    { label: "Cestina", icon: Trash2, run: () => remove(t.id) },
    {
      label: t.unread ? "Segna come letto" : "Segna come non letto",
      icon: t.unread ? MailOpen : Mail,
      run: () => toggleRead(t.id),
    },
    { label: t.starred ? "Togli speciale" : "Speciale", icon: Star, run: () => toggleStar(t.id) },
  ];
  return (
    <div
      className={cn(
        "absolute right-2 hidden items-center gap-0.5 rounded-lg border bg-island-raised p-0.5 shadow-float group-hover:flex",
        compact ? "top-1/2 -translate-y-1/2" : "top-2",
      )}
    >
      {actions.map(({ label, icon: Icon, run }) => (
        <Tooltip key={label}>
          <TooltipTrigger asChild>
            <button
              aria-label={label}
              onClick={(e) => {
                e.stopPropagation();
                run();
              }}
              className="flex size-7 items-center justify-center rounded-md text-muted-foreground hover:bg-hover hover:text-foreground"
            >
              <Icon className="size-4" strokeWidth={1.75} />
            </button>
          </TooltipTrigger>
          <TooltipContent>{label}</TooltipContent>
        </Tooltip>
      ))}
    </div>
  );
}
