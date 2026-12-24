/**
 * Smart Inbox "sections" layout (docs/UI_SPEC.md §4.2): the categories one under the other,
 * a few recent threads each, then the read ones gathered at the bottom.
 */
import { ChevronDown, MailOpen } from "lucide-react";
import { useState } from "react";

import type { Appearance, Gestures, Inbox } from "@/lib/settings-model";
import { cn } from "@/lib/utils";

import { CATEGORY_INFO, CATEGORY_ORDER } from "./categories";
import { useCategoryCounts, useSectionThreads } from "./data";
import { useSticky } from "./sticky";
import { rowHeight } from "./row-height";
import { useMail } from "./store";
import { ThreadRow } from "./thread-row";
import type { Account, Category, Folder } from "./types";

type Props = {
  folder: Folder | undefined;
  appearance: Appearance;
  inbox: Inbox;
  gestures: Gestures;
  accountById: Map<number, Account>;
  multiAccount: boolean;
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
    <div className="flex flex-col gap-1">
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
      {readGroup && anyRead && (
        <Section
          {...props}
          category={null}
          filter="read"
          count={[...counts.values()].reduce((s, n) => s + n.total - n.unread, 0)}
          unread={0}
        />
      )}
    </div>
  );
}

function Section({
  folder,
  appearance,
  inbox,
  gestures,
  accountById,
  multiAccount,
  category,
  filter,
  count,
  unread,
}: Props & {
  category: Category | null;
  filter: "all" | "unread" | "read";
  count: number;
  unread: number;
}) {
  const [collapsed, setCollapsed] = useState(false);
  const [limit, setLimit] = useState(inbox.perSection);
  const selectedId = useMail((s) => s.selectedId);
  const setCategory = useMail((s) => s.setCategory);
  // Opening a message marks it as read: it stays where it is while it is open.
  const threads = useSticky(
    useSectionThreads(folder, category, filter, limit),
    filter === "all" ? "off" : category ? "keep" : "hide",
  );
  const info = category ? CATEGORY_INFO[category] : { label: "Lette", icon: MailOpen };
  const Icon = info.icon;
  const more = count - threads.length;

  return (
    <div role="group" aria-label={info.label} data-inbox-section>
      <div className="sticky top-0 z-10 flex h-9 items-center gap-2 bg-island px-2">
        <button
          onClick={() => setCollapsed((c) => !c)}
          aria-expanded={!collapsed}
          className="group flex min-w-0 flex-1 items-center gap-2 text-left"
        >
          <Icon className="size-4 shrink-0 text-muted-foreground" strokeWidth={1.75} />
          <span className="truncate text-sm font-semibold">{info.label}</span>
          {unread > 0 && (
            <span className="text-xs font-semibold text-primary tabular">{unread}</span>
          )}
          <ChevronDown
            className={cn(
              "size-3.5 text-muted-foreground opacity-0 transition group-hover:opacity-100",
              collapsed && "-rotate-90 opacity-100",
            )}
          />
        </button>
        {more > 0 && !collapsed && (
          <button
            onClick={() =>
              category ? setCategory(category) : setLimit((l) => l + inbox.perSection * 4)
            }
            className="shrink-0 rounded-full px-2 py-0.5 text-xs text-muted-foreground hover:bg-hover hover:text-foreground"
          >
            {category ? `Mostra tutti (${count.toLocaleString("it-IT")})` : "Mostra altri"}
          </button>
        )}
      </div>
      {!collapsed &&
        threads.map((t) => (
          <div key={t.id} style={{ height: rowHeight(t, appearance) }}>
            <ThreadRow
              thread={t}
              account={accountById.get(t.accountId)}
              selected={t.id === selectedId}
              showAccount={multiAccount}
              appearance={appearance}
              gestures={gestures}
              role="inbox"
            />
          </div>
        ))}
    </div>
  );
}
