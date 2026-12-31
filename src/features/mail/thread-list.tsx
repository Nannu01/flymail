import { useQueryClient } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  ArrowLeft,
  KeyRound,
  Layers2,
  Loader2,
  Mail,
  MailOpen,
  Paperclip,
  Search,
  UserRoundPlus,
  WifiOff,
} from "lucide-react";
import { useCallback, useDeferredValue, useEffect, useMemo, useRef } from "react";

import { Button } from "@/components/ui/button";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { MenuButton } from "@/features/phone/menu-button";
import { isPhone, MOD } from "@/lib/platform";
import { useSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { Outbox } from "@/features/compose/outbox";

import { useMailActions } from "./actions";
import { BulkBar } from "./bulk-bar";
import { CATEGORY_INFO, CATEGORY_ORDER } from "./categories";
import {
  findThread,
  useMailAccounts,
  useCategoryCounts,
  useFolders,
  useSearch,
  useThreads,
} from "./data";
import { listController } from "./list-controller";
import { PullToRefresh } from "./pull-to-refresh";
import { rowHeight } from "./row-height";
import { SearchBar } from "./search-bar";
import { ReadAllButton, SectionsView } from "./smart-inbox";
import { useSticky } from "./sticky";
import { useMail, type QuickFilter } from "./store";
import { ThreadRow } from "./thread-row";
import type { Account, Category, Folder } from "./types";

export function ThreadList() {
  const settings = useSettings();
  const { appearance, gestures } = settings;
  const folderId = useMail((s) => s.folderId);
  const filter = useMail((s) => s.filter);
  const setFilter = useMail((s) => s.setFilter);
  const category = useMail((s) => s.category);
  const setCategory = useMail((s) => s.setCategory);
  const selectedId = useMail((s) => s.selectedId);
  const select = useMail((s) => s.select);
  const { accounts, isLoading: accountsLoading } = useMailAccounts();
  const folders = useFolders();
  const folder = folders.find((f) => f.key === folderId);
  const searchOpen = useMail((s) => s.search !== null);
  const multiAccount = (searchOpen || folderId.startsWith("all:")) && accounts.length > 1;
  const accountById = useMemo(() => new Map(accounts.map((a) => [a.id, a])), [accounts]);

  // Smart Inbox applies to inboxes only (docs/UI_SPEC.md §4.2).
  const layout = folder?.role === "inbox" ? settings.inbox.layout : "classic";
  // Searching covers every folder and account, so it replaces the list and its filters.
  const search = useMail((s) => s.search);
  const setSearch = useMail((s) => s.setSearch);
  const query = useDeferredValue(search?.trim() ?? "");
  const searching = search !== null && query !== "";
  const sections = !searching && layout === "sections" && category === null && filter === "all";
  const tabs = layout === "tabs" || (layout === "sections" && category !== null);
  const activeCategory = layout === "classic" ? null : category;

  const list = useThreads(folder, filter, activeCategory, !sections && !searching);
  const results = useSearch(searching ? query : "");
  const {
    threads: found,
    isLoading,
    hasNextPage,
    isFetchingNextPage,
    fetchNextPage,
  } = searching ? results : list;
  const threads = useSticky(found, !searching && filter === "unread" ? "keep" : "off");
  const checkedCount = useMail((s) => s.checked.size);
  const role = searching ? "custom" : (folder?.role ?? "custom");
  const troubled = accounts.filter(
    (a) =>
      (folder?.accountId === null || folder?.accountId === a.id) &&
      ["auth_required", "error", "offline"].includes(a.status),
  );

  const scrollRef = useRef<HTMLDivElement>(null);
  const readIds = useRef<number[]>([]);
  // The app does not use the React Compiler, so the virtualizer's unmemoizable API is fine.
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: sections ? 0 : threads.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: (i) => rowHeight(threads[i]!, appearance),
    overscan: 8,
    getItemKey: (i) => threads[i]!.id,
  });

  // Load the next page before the end of the list comes into view.
  const items = virtualizer.getVirtualItems();
  const lastIndex = items.length > 0 ? items[items.length - 1]!.index : 0;
  useEffect(() => {
    if (!sections && hasNextPage && !isFetchingNextPage && lastIndex >= threads.length - 40) {
      void fetchNextPage();
    }
  }, [sections, lastIndex, threads.length, hasNextPage, isFetchingNextPage, fetchNextPage]);

  // Heights depend on settings: re-measure when they change.
  useEffect(() => {
    virtualizer.measure();
  }, [appearance.density, appearance.previewLines, appearance.showAttachmentChips, virtualizer]);

  const move = useCallback(
    (delta: number) => {
      // Rows in display order, whatever the view: the DOM knows it best.
      const ids = [
        ...(scrollRef.current?.querySelectorAll<HTMLElement>("[data-thread-id]") ?? []),
      ].map((el) => Number(el.dataset.threadId));
      if (!sections) {
        const index = threads.findIndex((t) => t.id === selectedId);
        const next = Math.max(0, Math.min(threads.length - 1, (index < 0 ? -1 : index) + delta));
        if (threads[next]) {
          select(threads[next].id);
          virtualizer.scrollToIndex(next, { align: "auto" });
        }
        return;
      }
      if (ids.length === 0) return;
      const index = ids.indexOf(selectedId ?? -1);
      const next = ids[Math.max(0, Math.min(ids.length - 1, (index < 0 ? -1 : index) + delta))]!;
      select(next);
      scrollRef.current
        ?.querySelector(`[data-thread-id="${next}"]`)
        ?.scrollIntoView({ block: "nearest" });
    },
    [sections, threads, selectedId, select, virtualizer],
  );

  const moveSection = useCallback(
    (delta: number) => {
      const groups = [
        ...(scrollRef.current?.querySelectorAll<HTMLElement>("[data-inbox-section]") ?? []),
      ].filter((g) => g.querySelector("[data-thread-id]"));
      if (groups.length === 0) return false;
      const at = groups.findIndex((g) => g.querySelector(`[data-thread-id="${selectedId}"]`));
      const next = at < 0 ? (delta > 0 ? 0 : groups.length - 1) : at + delta;
      const row = groups[next]?.querySelector<HTMLElement>("[data-thread-id]");
      if (!row) return false;
      select(Number(row.dataset.threadId));
      row.scrollIntoView({ block: "nearest" });
      return true;
    },
    [selectedId, select],
  );

  // Shortcuts and actions work on whatever this list shows.
  const client = useQueryClient();
  useEffect(() => {
    listController.current = {
      move,
      moveSection,
      ids: () =>
        sections
          ? [
              ...[...(scrollRef.current?.querySelectorAll<HTMLElement>("[data-thread-id]") ?? [])]
                .map((el) => Number(el.dataset.threadId))
                .filter((id) => !readIds.current.includes(id)),
              ...readIds.current,
            ]
          : threads.map((t) => t.id),
      thread: (id) => threads.find((t) => t.id === id) ?? findThread(client, id),
      role: () => role,
      focus: () => scrollRef.current?.focus(),
    };
    return () => {
      listController.current = null;
    };
  }, [move, moveSection, sections, threads, role, client]);

  const unreadCount = folder?.unread ?? 0;
  const actions = useMailActions();
  const counts = useCategoryCounts(folder);
  /** What "all read" is about: the category on screen, or the whole folder. */
  const toRead = activeCategory ? (counts.get(activeCategory)?.unread ?? 0) : unreadCount;
  const total = folder?.total ?? threads.length;

  return (
    <section
      aria-label={folder?.name ?? "Messaggi"}
      className="flex h-full min-w-0 flex-col overflow-hidden rounded-island border surface shadow-island"
    >
      {checkedCount > 0 && <BulkBar role={role} />}
      <header
        data-tauri-drag-region
        className={cn(
          "flex shrink-0 flex-col gap-2.5 px-4 pt-4 pb-3 phone:gap-2 phone:pt-2 phone:pb-2",
          checkedCount > 0 && "hidden",
        )}
      >
        <div data-tauri-drag-region className="flex items-baseline gap-2 phone:items-center">
          <MenuButton />
          {/* On a phone one under the other: side by side there is no room for both. */}
          <div className="flex min-w-0 items-baseline gap-2 phone:flex-1 phone:flex-col phone:items-stretch phone:gap-0">
            <h1 className="truncate font-display text-xl font-semibold tracking-tight phone:leading-6">
              {search !== null ? "Ricerca" : (folder?.name ?? "Posta")}
            </h1>
            <span className="shrink-0 text-xs text-muted-foreground tabular phone:truncate phone:leading-4">
              {search !== null
                ? "in tutti gli account"
                : unreadCount > 0
                  ? `${unreadCount.toLocaleString("it-IT")} da leggere${
                      isPhone ? ` su ${total.toLocaleString("it-IT")}` : ""
                    }`
                  : `${total.toLocaleString("it-IT")} ${total === 1 ? "conversazione" : "conversazioni"}`}
            </span>
          </div>
          <span className="ml-auto" />
          {/* With the sections each one has its own. */}
          {search === null && !sections && filter !== "attachments" && folder && toRead > 0 && (
            <span className="flex self-center">
              <ReadAllButton onClick={() => void actions.readAll(folder, activeCategory, toRead)} />
            </span>
          )}
          {search === null && (
            <Button
              variant="ghost"
              size="icon-xs"
              className="self-center text-muted-foreground"
              aria-label="Cerca nella posta"
              title={`Cerca (${MOD}F)`}
              onClick={() => setSearch("")}
            >
              <Search />
            </Button>
          )}
        </div>
        {search !== null && (
          <SearchBar
            value={search}
            onChange={setSearch}
            filters={searching ? results.filters : []}
            ignored={searching ? results.ignored : []}
            onDown={() => {
              scrollRef.current?.focus();
              move(1);
            }}
          />
        )}
        {search === null && (
          <ToggleGroup
            type="single"
            size="sm"
            value={filter}
            onValueChange={(v) => v && setFilter(v as QuickFilter)}
            className="justify-start gap-1 phone:gap-2 phone:[&>button]:h-8 phone:[&>button]:px-3.5"
            aria-label="Filtro rapido"
          >
            <ToggleGroupItem value="all" className="h-7 rounded-full px-3 text-xs">
              <Layers2 className="size-3.5" /> Tutti
            </ToggleGroupItem>
            <ToggleGroupItem value="unread" className="h-7 rounded-full px-3 text-xs">
              <Mail className="size-3.5" /> Da leggere
            </ToggleGroupItem>
            <ToggleGroupItem value="attachments" className="h-7 rounded-full px-3 text-xs">
              <Paperclip className="size-3.5" /> Con allegati
            </ToggleGroupItem>
          </ToggleGroup>
        )}
        {tabs && search === null && (
          <CategoryTabs
            folder={folder}
            value={category}
            onChange={setCategory}
            backToSections={layout === "sections"}
          />
        )}
      </header>
      <div className="h-px shrink-0 bg-border" />
      {troubled.map((a) => (
        <AccountBanner key={a.id} account={a} />
      ))}
      {folder?.role === "drafts" && search === null && <Outbox accountId={folder.accountId} />}

      <PullToRefresh
        scrollRef={scrollRef}
        enabled={search === null && accounts.length > 0}
        accountId={folder?.accountId ?? null}
      >
        <div
          ref={scrollRef}
          // With sections, each one is a list of its own.
          role={sections ? "group" : "listbox"}
          tabIndex={0}
          aria-label="Conversazioni"
          aria-activedescendant={selectedId !== null ? `thread-${selectedId}` : undefined}
          data-thread-list
          aria-multiselectable={sections ? undefined : true}
          className={cn(
            "h-full overflow-y-auto overscroll-none px-1.5 py-1.5 outline-none phone:pb-20",
            // Room for the section title, which stays on top.
            sections && "scroll-pt-10",
          )}
        >
          {accounts.length === 0 && !accountsLoading ? (
            <Welcome />
          ) : sections ? (
            <SectionsView
              folder={folder}
              appearance={appearance}
              inbox={settings.inbox}
              gestures={gestures}
              accountById={accountById}
              multiAccount={multiAccount}
              scrollRef={scrollRef}
              readIds={readIds}
            />
          ) : isLoading ? (
            <div className="flex h-full items-center justify-center text-muted-foreground">
              <Loader2 className="size-5 animate-spin" />
            </div>
          ) : threads.length === 0 ? (
            <EmptyState filter={filter} searching={searching} />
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
                      gestures={gestures}
                      role={role}
                      showCategory={searching || (layout === "classic" && folder?.role === "inbox")}
                    />
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </PullToRefresh>
    </section>
  );
}

/** Tabs layout: chips that filter the inbox by category, with unread counts. */
function CategoryTabs({
  folder,
  value,
  onChange,
  backToSections,
}: {
  folder: Folder | undefined;
  value: Category | null;
  onChange: (c: Category | null) => void;
  backToSections: boolean;
}) {
  const counts = useCategoryCounts(folder);
  return (
    <div
      role="tablist"
      aria-label="Categorie"
      className="flex flex-wrap items-center gap-1 phone:-mx-4 phone:flex-nowrap phone:gap-2 phone:overflow-x-auto phone:px-4 phone:[&>button]:h-8 phone:[&>button]:shrink-0"
    >
      {backToSections ? (
        <button
          onClick={() => onChange(null)}
          className="flex h-7 items-center gap-1 rounded-full px-2.5 text-xs text-muted-foreground hover:bg-hover hover:text-foreground"
        >
          <ArrowLeft className="size-3.5" /> Sezioni
        </button>
      ) : (
        <Tab active={value === null} onClick={() => onChange(null)} label="Tutte" />
      )}
      {CATEGORY_ORDER.filter((c) => !backToSections || c === value).map((c) => {
        const { label, icon: Icon, tone, pill } = CATEGORY_INFO[c];
        const unread = counts.get(c)?.unread ?? 0;
        return (
          <Tab
            key={c}
            active={value === c}
            onClick={() => onChange(c)}
            label={label}
            icon={<Icon className={cn("size-3.5", tone)} strokeWidth={2} />}
            badge={unread}
            pill={pill}
          />
        );
      })}
    </div>
  );
}

function Tab({
  active,
  onClick,
  label,
  icon,
  badge = 0,
  pill,
}: {
  active: boolean;
  onClick: () => void;
  label: string;
  icon?: React.ReactNode;
  badge?: number;
  pill?: string;
}) {
  return (
    <button
      role="tab"
      aria-selected={active}
      onClick={onClick}
      className={cn(
        "flex h-7 items-center gap-1.5 rounded-full border px-2.5 text-xs transition-colors",
        active
          ? "border-transparent bg-selection font-medium"
          : "text-muted-foreground hover:bg-hover",
      )}
    >
      {icon}
      {label}
      {badge > 0 && (
        <span className={cn("rounded-full px-1.5 font-semibold text-foreground tabular", pill)}>
          {badge}
        </span>
      )}
    </button>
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
          ? account.provider === "gmail"
            ? `Google ha revocato l'accesso a ${account.label}.`
            : `${account.label} non accetta più la password salvata.`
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

function EmptyState({ filter, searching }: { filter: QuickFilter; searching: boolean }) {
  return (
    <div className="flex h-full flex-col items-center justify-center gap-2 px-6 text-center text-muted-foreground">
      <MailOpen className="size-8" strokeWidth={1.25} />
      <p className="text-sm">
        {searching
          ? "Nessun risultato nella posta scaricata."
          : filter === "all"
            ? "Nessun messaggio qui. Goditi il silenzio."
            : "Nessun messaggio con questo filtro."}
      </p>
    </div>
  );
}
