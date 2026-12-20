import { useVirtualizer } from "@tanstack/react-virtual";
import {
  Archive,
  CalendarCheck,
  KeyRound,
  Loader2,
  Mail,
  MailOpen,
  Paperclip,
  Star,
  Trash2,
  UserRoundPlus,
  WifiOff,
} from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef } from "react";
import { toast } from "sonner";

import { AccountDot } from "@/components/mail/account-mark";
import { AttachmentChip } from "@/components/mail/attachment";
import { SenderAvatar } from "@/components/mail/sender-avatar";
import { Button } from "@/components/ui/button";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { Appearance } from "@/lib/settings-model";
import { accountColorCss } from "@/lib/colors";
import { listDate } from "@/lib/format";
import { useSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { useAccounts, useFolders, useThreads } from "./data";
import { rowHeight } from "./row-height";
import { useMail, type QuickFilter } from "./store";
import type { Account, ThreadSummary } from "./types";

const later = () => toast("Le azioni sui messaggi arrivano nella fase 3");

export function ThreadList() {
  const { appearance } = useSettings();
  const folderId = useMail((s) => s.folderId);
  const filter = useMail((s) => s.filter);
  const setFilter = useMail((s) => s.setFilter);
  const selectedId = useMail((s) => s.selectedId);
  const select = useMail((s) => s.select);
  const { accounts, isLoading: accountsLoading } = useAccounts();
  const folders = useFolders();
  const folder = folders.find((f) => f.key === folderId);
  const multiAccount = folderId.startsWith("all:") && accounts.length > 1;
  const accountById = useMemo(() => new Map(accounts.map((a) => [a.id, a])), [accounts]);
  const { threads, isLoading, hasNextPage, isFetchingNextPage, fetchNextPage } = useThreads(
    folder,
    filter,
  );
  const troubled = accounts.filter(
    (a) =>
      (folder?.accountId === null || folder?.accountId === a.id) &&
      ["auth_required", "error", "offline"].includes(a.status),
  );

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

  // Load the next page before the end of the list comes into view.
  const items = virtualizer.getVirtualItems();
  const lastIndex = items.length > 0 ? items[items.length - 1]!.index : 0;
  useEffect(() => {
    if (hasNextPage && !isFetchingNextPage && lastIndex >= threads.length - 40) {
      void fetchNextPage();
    }
  }, [lastIndex, threads.length, hasNextPage, isFetchingNextPage, fetchNextPage]);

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
  const total = folder?.total ?? threads.length;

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
              : `${total.toLocaleString("it-IT")} conversazioni`}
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
      {troubled.map((a) => (
        <AccountBanner key={a.id} account={a} />
      ))}

      <div
        ref={scrollRef}
        role="listbox"
        tabIndex={0}
        aria-label="Conversazioni"
        aria-activedescendant={selectedId !== null ? `thread-${selectedId}` : undefined}
        onKeyDown={onKeyDown}
        className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-1.5 py-1.5 outline-none"
      >
        {accounts.length === 0 && !accountsLoading ? (
          <Welcome />
        ) : isLoading ? (
          <div className="flex h-full items-center justify-center text-muted-foreground">
            <Loader2 className="size-5 animate-spin" />
          </div>
        ) : threads.length === 0 ? (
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
                    account={accountById.get(t.accountId)}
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

/** Problems that need the user: revoked access, a failing or unreachable server. */
function AccountBanner({ account }: { account: Account }) {
  const openWizard = useMail((s) => s.openWizard);
  const revoked = account.status === "auth_required";
  const offline = account.status === "offline";
  const Icon = revoked ? KeyRound : WifiOff;
  return (
    <div
      role="status"
      className="mx-2 mt-2 flex items-center gap-2.5 rounded-[10px] px-3 py-2 text-sm"
      style={{
        background: `color-mix(in oklch, var(${revoked ? "--destructive" : "--warning"}) 12%, transparent)`,
      }}
    >
      <Icon className="size-4 shrink-0" strokeWidth={1.75} />
      <span className="min-w-0 flex-1">
        {revoked
          ? `Google ha revocato l'accesso a ${account.label}.`
          : offline
            ? `${account.label} non è raggiungibile: riprovo tra poco.`
            : `La sincronizzazione di ${account.label} non è riuscita.`}
      </span>
      {revoked ? (
        <Button size="xs" onClick={() => openWizard(account.id)}>
          Ricollega
        </Button>
      ) : (
        <Button
          size="xs"
          variant="ghost"
          title={account.statusDetail ?? undefined}
          onClick={() => void api.mail.syncNow(account.id)}
        >
          Riprova
        </Button>
      )}
    </div>
  );
}

function Welcome() {
  const openWizard = useMail((s) => s.openWizard);
  return (
    <div className="flex h-full flex-col items-center justify-center gap-3 px-6 text-center">
      <UserRoundPlus className="size-9 text-muted-foreground" strokeWidth={1.25} />
      <p className="font-display text-lg font-semibold">Benvenuto in Flymail</p>
      <p className="max-w-64 text-sm text-muted-foreground">
        Collega il primo account per vedere qui la tua posta.
      </p>
      <Button onClick={() => openWizard()}>Aggiungi il primo account</Button>
    </div>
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
  account,
  selected,
  showAccount,
  appearance,
}: {
  thread: ThreadSummary;
  account: Account | undefined;
  selected: boolean;
  showAccount: boolean;
  appearance: Appearance;
}) {
  const select = useMail((s) => s.select);
  const accountColor = account ? accountColorCss(account.color) : "var(--muted-foreground)";
  const indicator = showAccount && account ? appearance.accountIndicator : "none";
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
        showAccount ? account?.label : null,
        t.attachmentCount > 0 ? `${t.attachmentCount} allegati` : null,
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
            {indicator === "dot" && account && <AccountDot account={account} className="size-2" />}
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
                {t.attachmentCount > 2 && (
                  <span className="text-2xs text-muted-foreground">+{t.attachmentCount - 2}</span>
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

/** Hover actions. Changing mail on the server arrives in phase 3; until then they explain. */
function RowActions({ thread: t, compact }: { thread: ThreadSummary; compact: boolean }) {
  const actions = [
    { label: "Archivia", icon: Archive, run: later },
    { label: "Cestina", icon: Trash2, run: later },
    {
      label: t.unread ? "Segna come letto" : "Segna come non letto",
      icon: t.unread ? MailOpen : Mail,
      run: later,
    },
    { label: t.starred ? "Togli speciale" : "Speciale", icon: Star, run: later },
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
