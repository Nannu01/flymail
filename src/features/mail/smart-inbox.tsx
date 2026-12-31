/**
 * Smart Inbox "sections" layout (docs/UI_SPEC.md §4.2): the categories one under the other,
 * a few recent threads each, then all the read ones gathered at the bottom.
 */
import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import { CheckCheck, ChevronDown, MailOpen, type LucideIcon } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import type { Appearance, Gestures, Inbox } from "@/lib/settings-model";
import { isPhone } from "@/lib/platform";
import { cn } from "@/lib/utils";

import { useMailActions } from "./actions";
import { CATEGORY_INFO, CATEGORY_ORDER } from "./categories";
import { useCategoryCounts, useSectionThreads, useThreads } from "./data";
import { useSticky } from "./sticky";
import { rowHeight } from "./row-height";
import { useMail } from "./store";
import { ThreadRow } from "./thread-row";
import type { Account, Category, Folder, ThreadSummary } from "./types";

type Props = {
  folder: Folder | undefined;
  appearance: Appearance;
  inbox: Inbox;
  gestures: Gestures;
  accountById: Map<number, Account>;
  multiAccount: boolean;
  scrollRef: React.RefObject<HTMLDivElement | null>;
  /** Every loaded thread of "Lette", also those not rendered. */
  readIds: React.RefObject<number[]>;
};

export function SectionsView(props: Props) {
  const counts = useCategoryCounts(props.folder);
  const { readGroup } = props.inbox;
  const visible = CATEGORY_ORDER.filter((c) => {
    const n = counts.get(c);
    return readGroup ? (n?.unread ?? 0) > 0 : (n?.total ?? 0) > 0;
  });
  const anyRead = [...counts.values()].some((n) => n.total > n.unread);
  if (counts.size > 0 && visible.length === 0 && !(readGroup && anyRead)) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 px-6 text-center text-muted-foreground">
        <MailOpen className="size-8" strokeWidth={1.25} />
        <p className="text-sm">Posta in arrivo vuota. Goditi il silenzio.</p>
      </div>
    );
  }
  return (
    <div data-inbox-sections className="flex flex-col gap-2.5 phone:gap-3">
      {visible.map((c) => (
        <Section
          key={c}
          {...props}
          category={c}
          filter={readGroup ? "unread" : "all"}
          count={readGroup ? (counts.get(c)?.unread ?? 0) : (counts.get(c)?.total ?? 0)}
          unread={counts.get(c)?.unread ?? 0}
        />
      ))}
      {readGroup && anyRead && <ReadSection {...props} />}
    </div>
  );
}

function Section({
  category,
  filter,
  count,
  unread,
  ...props
}: Props & {
  category: Category;
  filter: "all" | "unread";
  count: number;
  unread: number;
}) {
  const [collapsed, setCollapsed] = useState(false);
  const setCategory = useMail((s) => s.setCategory);
  const actions = useMailActions();
  // Opening a message marks it as read: it stays where it is while it is open.
  const threads = useSticky(
    useSectionThreads(props.folder, category, filter, props.inbox.perSection),
    filter === "all" ? "off" : "keep",
  );
  const { label, icon, color } = CATEGORY_INFO[category];

  return (
    <Box label={label} color={color}>
      <SectionHeader
        label={label}
        icon={icon}
        unread={unread}
        collapsed={collapsed}
        onToggle={() => setCollapsed((c) => !c)}
      >
        {unread > 0 && props.folder && (
          <ReadAllButton onClick={() => void actions.readAll(props.folder!, category, unread)} />
        )}
        {count > threads.length && !collapsed && (
          <button
            onClick={() => setCategory(category)}
            className="shrink-0 rounded-full px-2 py-1 text-xs text-muted-foreground transition-colors hover:bg-foreground/8 hover:text-foreground"
          >
            {/* On a phone the name of the section needs the room. */}
            {isPhone ? "Tutti" : `Tutti (${count.toLocaleString("it-IT")})`}
          </button>
        )}
      </SectionHeader>
      {!collapsed && threads.length > 0 && (
        <div
          role="listbox"
          aria-label={label}
          aria-multiselectable
          data-section-list
          className="p-1"
        >
          {threads.map((t) => (
            <div key={t.id} role="presentation" style={{ height: rowHeight(t, props.appearance) }}>
              <SectionRow {...props} thread={t} />
            </div>
          ))}
        </div>
      )}
    </Box>
  );
}

/** "Lette": the whole read mail, loaded and rendered as it scrolls into view. */
function ReadSection(props: Props) {
  const { appearance, scrollRef, readIds } = props;
  const [collapsed, setCollapsed] = useState(false);
  const selectedId = useMail((s) => s.selectedId);
  const list = useThreads(props.folder, "read");
  const threads = useSticky(list.threads, "hide");
  const { hasNextPage, isFetchingNextPage, fetchNextPage } = list;

  // Where the rows start inside the scrolling list: it moves as the sections above change.
  const bodyRef = useRef<HTMLDivElement>(null);
  const [margin, setMargin] = useState(0);
  const measure = useCallback(() => {
    const [body, scroller] = [bodyRef.current, scrollRef.current];
    if (!body || !scroller) return;
    const top = body.getBoundingClientRect().top - scroller.getBoundingClientRect().top;
    setMargin(Math.round(top + scroller.scrollTop));
  }, [scrollRef]);
  useLayoutEffect(() => {
    measure();
    const sections = bodyRef.current?.closest("[data-inbox-sections]");
    if (!sections) return;
    const observer = new ResizeObserver(measure);
    observer.observe(sections);
    return () => observer.disconnect();
  }, [measure, collapsed]);

  // The open row, its neighbours and the first one are always there, for the keyboard.
  const selected = threads.findIndex((t) => t.id === selectedId);
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: collapsed ? 0 : threads.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: (i) => rowHeight(threads[i]!, appearance),
    getItemKey: (i) => threads[i]!.id,
    overscan: 8,
    scrollMargin: margin,
    rangeExtractor: (range) => {
      const extra = selected < 0 ? [0] : [0, selected - 1, selected, selected + 1];
      const all = new Set([
        ...extra.filter((i) => i >= 0 && i < range.count),
        ...defaultRangeExtractor(range),
      ]);
      return [...all].sort((a, b) => a - b);
    },
  });
  useEffect(() => {
    virtualizer.measure();
  }, [appearance.density, appearance.previewLines, appearance.showAttachmentChips, virtualizer]);

  const lastVisible = virtualizer.range?.endIndex ?? 0;
  useEffect(() => {
    if (!collapsed && hasNextPage && !isFetchingNextPage && lastVisible >= threads.length - 40) {
      void fetchNextPage();
    }
  }, [collapsed, lastVisible, threads.length, hasNextPage, isFetchingNextPage, fetchNextPage]);

  useEffect(() => {
    readIds.current = collapsed ? [] : threads.map((t) => t.id);
    return () => {
      readIds.current = [];
    };
  }, [collapsed, threads, readIds]);

  return (
    <Box label="Lette" color="var(--muted-foreground)">
      <SectionHeader
        label="Lette"
        icon={MailOpen}
        unread={0}
        collapsed={collapsed}
        onToggle={() => setCollapsed((c) => !c)}
      />
      <div
        ref={bodyRef}
        // Without rows it would be a list of nothing.
        {...(virtualizer.getVirtualItems().length > 0 && {
          role: "listbox",
          "aria-label": "Lette",
          "aria-multiselectable": true,
          "data-section-list": "",
        })}
        style={{ height: virtualizer.getTotalSize(), position: "relative" }}
      >
        {virtualizer.getVirtualItems().map((item) => (
          <div
            key={item.key}
            role="presentation"
            style={{
              position: "absolute",
              top: 0,
              left: 0,
              width: "100%",
              height: item.size,
              transform: `translateY(${item.start - margin}px)`,
            }}
          >
            <SectionRow {...props} thread={threads[item.index]!} />
          </div>
        ))}
      </div>
    </Box>
  );
}

/** Clipped without scrolling by itself, or the name could not stay on top. */
function Box({
  label,
  color,
  children,
}: {
  label: string;
  color: string;
  children: React.ReactNode;
}) {
  return (
    <div
      role="group"
      aria-label={label}
      data-inbox-section
      className="category overflow-clip rounded-2xl"
      style={{ "--tone": color } as React.CSSProperties}
    >
      {children}
    </div>
  );
}

function SectionRow({
  thread,
  accountById,
  multiAccount,
  appearance,
  gestures,
}: Props & { thread: ThreadSummary }) {
  const selected = useMail((s) => s.selectedId === thread.id);
  return (
    <ThreadRow
      thread={thread}
      account={accountById.get(thread.accountId)}
      selected={selected}
      showAccount={multiAccount}
      appearance={appearance}
      gestures={gestures}
      role="inbox"
    />
  );
}

export function ReadAllButton({ onClick }: { onClick: () => void }) {
  return (
    <Button
      variant="ghost"
      size="icon-xs"
      aria-label="Segna tutte come lette"
      title="Segna tutte come lette"
      onClick={onClick}
      className="shrink-0 text-muted-foreground"
    >
      <CheckCheck />
    </Button>
  );
}

function SectionHeader({
  label,
  icon: Icon,
  unread,
  collapsed,
  onToggle,
  children,
}: {
  label: string;
  icon: LucideIcon;
  unread: number;
  collapsed: boolean;
  onToggle: () => void;
  children?: React.ReactNode;
}) {
  return (
    <div className="category-head sticky -top-1.5 z-10 flex h-10 items-center gap-1 pr-1.5 pl-2 phone:h-12 phone:pl-2.5">
      <button
        onClick={onToggle}
        aria-expanded={!collapsed}
        className="group flex h-full min-w-0 flex-1 items-center gap-2 text-left"
      >
        <span className="category-badge flex size-6 shrink-0 items-center justify-center rounded-lg phone:size-7">
          <Icon className="size-3.5 phone:size-4" strokeWidth={2.2} />
        </span>
        <span className="truncate text-sm font-semibold">{label}</span>
        {unread > 0 && (
          <span
            key={unread}
            className="category-count pop min-w-5 rounded-full px-1.5 text-center text-2xs font-semibold tabular"
          >
            {unread.toLocaleString("it-IT")}
          </span>
        )}
        <ChevronDown
          className={cn(
            "size-3.5 shrink-0 text-muted-foreground opacity-0 transition group-hover:opacity-100 phone:opacity-100",
            collapsed && "-rotate-90 opacity-100",
          )}
        />
      </button>
      {children}
    </div>
  );
}
