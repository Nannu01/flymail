/**
 * Mail data from the backend through TanStack Query. The backend announces changes with
 * events (`mail-changed`, `accounts-changed`, `sync-progress`) and the queries reload.
 */
import {
  keepPreviousData,
  useInfiniteQuery,
  useQueries,
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useEffect, useMemo, useRef } from "react";
import { toast } from "sonner";

import type { Cursor, Folder_Serialize } from "@/lib/bindings";
import type { AccountColor } from "@/lib/colors";
import { isPhone } from "@/lib/platform";
import { mustListen } from "@/lib/ready";
import { api, isTauri } from "@/lib/tauri";
import { eventsKey, kindsKey } from "@/features/ai/data";
import { useCalendar } from "@/features/calendar/store";
import { useDrafts } from "@/features/compose/data";
import { composeMailto, openDraft, useCompose } from "@/features/compose/store";

import { useMail, type QuickFilter } from "./store";
import {
  listedAt,
  toSummary,
  type BackendThread,
  type ThreadSummary,
  type Account,
  type AccountStatus,
  type Category,
  type Folder,
  type FolderRole,
  type SyncProgress,
} from "./types";

export const PAGE_SIZE = 200;

export const mailKeys = {
  all: ["mail"] as const,
  accounts: ["mail", "accounts"] as const,
  folders: ["mail", "folders"] as const,
  threads: (folderIds: number[], filter: QuickFilter | "read", category: Category | null) =>
    ["mail", "threads", folderIds, filter, category] as const,
  preview: (folderIds: number[], filter: string, category: Category | null, limit: number) =>
    ["mail", "threads", "preview", folderIds, filter, category, limit] as const,
  counts: (folderIds: number[]) => ["mail", "threads", "counts", folderIds] as const,
  search: (query: string) => ["mail", "threads", "search", query] as const,
  rules: ["mail", "rules"] as const,
  lessons: ["mail", "lessons"] as const,
  imagesAllowed: ["mail", "images-allowed"] as const,
  snoozed: ["mail", "threads", "snoozed"] as const,
  thread: (id: number) => ["mail", "thread", id] as const,
  body: (id: number) => ["mail", "body", id] as const,
  labels: (ids: number[]) => ["mail", "thread", "labels", ids] as const,
  sync: ["mail", "sync"] as const,
  googleClient: ["accounts", "google-client"] as const,
  servers: (account: number) => ["accounts", "servers", account] as const,
  dav: (account: number) => ["accounts", "dav", account] as const,
};

export function useAccounts(): { accounts: Account[]; isLoading: boolean } {
  const q = useQuery({ queryKey: mailKeys.accounts, queryFn: api.mail.accounts });
  const accounts = useMemo(
    () =>
      (q.data ?? []).map((a) => ({
        ...a,
        color: a.color as AccountColor,
        status: a.status as AccountStatus,
      })),
    [q.data],
  );
  return { accounts, isLoading: q.isLoading };
}

/** The accounts whose mail the user wants here. */
export function useMailAccounts(): { accounts: Account[]; isLoading: boolean } {
  const { accounts, isLoading } = useAccounts();
  return useMemo(
    () => ({ accounts: accounts.filter((a) => a.services.mail), isLoading }),
    [accounts, isLoading],
  );
}

/** Order of the system folders in the sidebar. */
const ROLE_ORDER: FolderRole[] = [
  "inbox",
  "starred",
  "drafts",
  "sent",
  "archive",
  "all",
  "spam",
  "trash",
];
const UNIFIED_NAMES: Partial<Record<FolderRole, string>> = {
  inbox: "Posta in arrivo",
  starred: "Speciali",
  drafts: "Bozze",
  sent: "Inviati",
  archive: "Archivio",
  all: "Tutti i messaggi",
  spam: "Spam",
  trash: "Cestino",
};
/** Unread counts that matter: elsewhere (sent, trash…) they are noise. */
const COUNT_UNREAD: FolderRole[] = ["inbox", "spam", "custom"];

export function buildFolders(
  accounts: Account[],
  rows: Folder_Serialize[],
  /** Conversations put off with "Ricorda dopo". */
  snoozed = 0,
  /** The accounts of the drafts that are only on this device, one for each. */
  unsent: number[] = [],
): Folder[] {
  const here = (r: string, account: number | null) =>
    r === "drafts" ? unsent.filter((a) => account === null || a === account).length : 0;
  const visible = rows.filter((f) => !f.hidden);
  const role = (f: Folder_Serialize) =>
    (ROLE_ORDER.includes(f.role as FolderRole) ? f.role : "custom") as FolderRole;
  const unified: Folder[] = ROLE_ORDER.flatMap((r) => {
    const members = visible.filter((f) => role(f) === r);
    if (members.length === 0 && r !== "inbox") return [];
    return [
      {
        key: `all:${r}`,
        accountId: null,
        role: r,
        name: UNIFIED_NAMES[r]!,
        color: null,
        unread: COUNT_UNREAD.includes(r) ? members.reduce((s, f) => s + f.unread, 0) : 0,
        total: members.reduce((s, f) => s + f.total, 0) + here(r, null),
        folderIds: members.map((f) => f.id),
      },
    ];
  });
  // Only when there are some, right after the inbox.
  if (snoozed > 0)
    unified.splice(1, 0, {
      key: "all:snoozed",
      accountId: null,
      role: "snoozed",
      name: "Da ricordare",
      color: null,
      unread: 0,
      total: snoozed,
      folderIds: [],
    });
  const perAccount = accounts.flatMap((a) => {
    const mine = visible.filter((f) => f.accountId === a.id);
    const system = ROLE_ORDER.flatMap((r) => mine.filter((f) => role(f) === r));
    const custom = mine
      .filter((f) => role(f) === "custom")
      .sort((x, y) => x.name.localeCompare(y.name, "it"));
    return [...system, ...custom].map((f): Folder => ({
      key: `${a.id}:${f.id}`,
      accountId: a.id,
      role: role(f),
      name: f.name,
      color: f.color,
      unread: COUNT_UNREAD.includes(role(f)) ? f.unread : 0,
      total: f.total + here(role(f), a.id),
      folderIds: [f.id],
    }));
  });
  return [...unified, ...perAccount];
}

export function useFolders(): Folder[] {
  const { accounts } = useAccounts();
  const q = useQuery({ queryKey: mailKeys.folders, queryFn: api.mail.folders });
  const snoozed = useSnoozed().length;
  const drafts = useDrafts();
  return useMemo(() => {
    // The others are in the folder already; what is leaving is no longer a draft.
    const unsent = drafts
      .filter((d) => !d.synced && (d.state === "editing" || d.state === "failed"))
      .map((d) => d.accountId);
    return buildFolders(accounts, q.data ?? [], snoozed, unsent);
  }, [accounts, q.data, snoozed, drafts]);
}

const NO_THREADS: BackendThread[] = [];

/** The conversations put off, the first to come back on top. */
export function useSnoozed(): BackendThread[] {
  return useQuery({ queryKey: mailKeys.snoozed, queryFn: api.actions.snoozed }).data ?? NO_THREADS;
}

/** The labels the user made in an account (Gmail's own folders are not among them). */
export function useUserLabels(accountId: number | null) {
  const q = useQuery({ queryKey: mailKeys.folders, queryFn: api.mail.folders });
  return useMemo(
    () =>
      (q.data ?? [])
        .filter((f) => f.accountId === accountId && f.role === "custom" && !f.hidden)
        .sort((a, b) => a.name.localeCompare(b.name, "it")),
    [q.data, accountId],
  );
}

/** Threads of a folder, newest first, loaded in pages as the list scrolls. */
export function useThreads(
  folder: Folder | undefined,
  filter: QuickFilter | "read",
  category: Category | null = null,
  enabled = true,
) {
  const folderIds = folder?.folderIds ?? [];
  const isSnoozed = folder?.role === "snoozed";
  const snoozed = useSnoozed();
  const q = useInfiniteQuery({
    queryKey: mailKeys.threads(folderIds, filter, category),
    enabled: enabled && folderIds.length > 0,
    initialPageParam: null as { at: number; id: number } | null,
    queryFn: ({ pageParam }) =>
      api.mail.threads({
        folders: folderIds,
        category,
        filter,
        after: pageParam,
        limit: PAGE_SIZE,
      }),
    getNextPageParam: (last) => {
      if (last.length < PAGE_SIZE) return undefined;
      const t = last[last.length - 1]!;
      return { at: listedAt(t), id: t.id };
    },
    placeholderData: keepPreviousData,
  });
  const threads = useMemo(
    () =>
      isSnoozed
        ? snoozed
            .filter((t) =>
              filter === "unread"
                ? t.unreadCount > 0
                : filter !== "attachments" || t.attachmentCount > 0,
            )
            .map(toSummary)
        : (q.data?.pages ?? []).flat().map(toSummary),
    [q.data, isSnoozed, snoozed, filter],
  );
  return {
    threads,
    isLoading: q.isLoading,
    hasNextPage: q.hasNextPage && !isSnoozed,
    isFetchingNextPage: q.isFetchingNextPage,
    fetchNextPage: q.fetchNextPage,
  };
}

/** Results of a search over every account, with the operators the backend recognized. */
export function useSearch(query: string) {
  const q = useInfiniteQuery({
    queryKey: mailKeys.search(query),
    enabled: query !== "",
    initialPageParam: null as Cursor | null,
    queryFn: ({ pageParam }) => api.mail.search(query, pageParam, 100),
    getNextPageParam: (last) => last.next,
    placeholderData: keepPreviousData,
  });
  const threads = useMemo(
    () => (q.data?.pages ?? []).flatMap((p) => p.threads.map(toSummary)),
    [q.data],
  );
  const first = q.data?.pages[0];
  return {
    threads,
    filters: first?.filters ?? [],
    ignored: first?.ignored ?? [],
    isLoading: q.isLoading,
    hasNextPage: q.hasNextPage,
    isFetchingNextPage: q.isFetchingNextPage,
    fetchNextPage: q.fetchNextPage,
  };
}

/** The first few threads of a Smart Inbox section. */
export function useSectionThreads(
  folder: Folder | undefined,
  category: Category | null,
  filter: "all" | "unread" | "read",
  limit: number,
) {
  const folderIds = folder?.folderIds ?? [];
  const q = useQuery({
    queryKey: mailKeys.preview(folderIds, filter, category, limit),
    enabled: folderIds.length > 0,
    queryFn: () => api.mail.threads({ folders: folderIds, category, filter, after: null, limit }),
    placeholderData: keepPreviousData,
  });
  return useMemo(() => (q.data ?? []).map(toSummary), [q.data]);
}

/** The latest threads of some categories, together. */
export function useCategoryThreads(
  folder: Folder | undefined,
  categories: Category[],
  filter: "unread" | "read",
  limit: number,
) {
  const folderIds = folder?.folderIds ?? [];
  return useQueries({
    queries: categories.map((category) => ({
      queryKey: mailKeys.preview(folderIds, filter, category, limit),
      enabled: folderIds.length > 0,
      queryFn: () => api.mail.threads({ folders: folderIds, category, filter, after: null, limit }),
      placeholderData: keepPreviousData,
    })),
    combine: (found) =>
      found
        .flatMap((q) => q.data ?? [])
        .sort((a, b) => b.lastMessageAt - a.lastMessageAt)
        .slice(0, limit)
        .map(toSummary),
  });
}

/** Threads and unread threads per category, for the section headers and the tabs. */
export function useCategoryCounts(folder: Folder | undefined) {
  const folderIds = folder?.folderIds ?? [];
  const q = useQuery({
    queryKey: mailKeys.counts(folderIds),
    enabled: folderIds.length > 0,
    queryFn: () => api.mail.categoryCounts(folderIds),
    placeholderData: keepPreviousData,
  });
  return useMemo(() => {
    const map = new Map<Category, { total: number; unread: number }>();
    for (const c of q.data ?? []) map.set(c.category, { total: c.total, unread: c.unread });
    return map;
  }, [q.data]);
}

export function useCategoryRules() {
  return useQuery({ queryKey: mailKeys.rules, queryFn: api.mail.categoryRules });
}

/** What the app has learned from the user's corrections. */
export function useLessons() {
  return useQuery({ queryKey: mailKeys.lessons, queryFn: api.mail.lessons });
}

export function useThreadDetail(id: number | null) {
  return useQuery({
    queryKey: mailKeys.thread(id ?? -1),
    queryFn: () => api.mail.thread(id!),
    enabled: id !== null,
  });
}

export function useMessageBody(id: number, enabled: boolean) {
  return useQuery({
    queryKey: mailKeys.body(id),
    queryFn: () => api.mail.body(id),
    enabled,
    staleTime: Infinity,
    retry: 1,
  });
}

export function useSyncProgress(): SyncProgress[] {
  return useQuery({ queryKey: mailKeys.sync, queryFn: api.mail.syncStatus }).data ?? [];
}

export function invalidateMail(client: QueryClient) {
  void client.invalidateQueries({ queryKey: mailKeys.folders });
  void client.invalidateQueries({ queryKey: ["mail", "threads"] });
  void client.invalidateQueries({ queryKey: ["mail", "thread"] });
}

/** A conversation some list or the reader has already loaded. */
export function findThread(client: QueryClient, id: number): ThreadSummary | undefined {
  const detail = client.getQueryData<{ thread: BackendThread }>(mailKeys.thread(id));
  if (detail) return toSummary(detail.thread);
  for (const [, data] of client.getQueriesData<unknown>({ queryKey: ["mail", "threads"] })) {
    // Section previews are plain arrays of threads, longer lists come in pages.
    const pages = (data as { pages?: unknown[] } | undefined)?.pages;
    const rows = (Array.isArray(data) ? data : (pages ?? []).flat()) as Partial<BackendThread>[];
    const row = rows.find((t) => t.id === id && t.subject !== undefined);
    if (row) return toSummary(row as BackendThread);
  }
  return undefined;
}

async function announceReminders(threads: number[]) {
  const [first] = threads;
  if (first === undefined) return;
  let text = `${threads.length} conversazioni da ricordare`;
  let description = "Mi avevi chiesto di ricordartelo ora.";
  if (threads.length === 1) {
    const detail = await api.mail.thread(first).catch(() => null);
    if (!detail) return;
    text = detail.thread.subject || "(nessun oggetto)";
    if (detail.thread.waitingReply) description = "Nessuno ha ancora risposto.";
  }
  toast(text, {
    description,
    duration: 15_000,
    action: {
      label: "Apri",
      onClick: () => {
        const mail = useMail.getState();
        mail.setFolder("all:inbox");
        if (threads.length === 1) mail.select(first);
      },
    },
  });
}

/** What a click on a notification opens (src-tauri/src/notify.rs). */
type Target =
  | { kind: "thread"; id: number }
  | { kind: "inbox"; account: number }
  | { kind: "reminders" }
  | { kind: "day"; at: number }
  | { kind: "accounts" };

function openTarget(target: Target, folders: Folder[]) {
  const mail = useMail.getState();
  // Whatever covers it: the app may have been left anywhere.
  mail.setSettingsOpen(false);
  if (isPhone) useCompose.getState().minimizeAll();
  switch (target.kind) {
    case "thread":
      mail.setFolder("all:inbox");
      mail.select(target.id);
      return;
    case "inbox": {
      const inbox = folders.find((f) => f.role === "inbox" && f.accountId === target.account);
      mail.setFolder(inbox?.key ?? "all:inbox");
      return;
    }
    case "reminders":
      mail.setFolder("all:inbox");
      return;
    case "day":
      mail.setSection("calendar");
      useCalendar.getState().setDay(new Date(target.at));
      return;
    case "accounts":
      mail.setSettingsOpen(true, "accounts");
  }
}

/** Subscribes to the backend's events; mounted once by the app shell. */
export function useMailEvents() {
  const client = useQueryClient();
  const folders = useFolders();
  const known = useRef(folders);
  useEffect(() => {
    known.current = folders;
  }, [folders]);
  useEffect(() => {
    if (!isTauri) return;
    let disposed = false;
    const unlisten: (() => void)[] = [];
    // Batches keep arriving while the whole mailbox is downloaded: show the first at once,
    // then reload every few seconds.
    let pending: ReturnType<typeof setTimeout> | null = null;
    let last = 0;
    const changed = () => {
      if (pending) return;
      const wait = Date.now() - last > 3000 ? 200 : 3000;
      pending = setTimeout(() => {
        pending = null;
        last = Date.now();
        invalidateMail(client);
      }, wait);
    };
    const subscribe = import("@tauri-apps/api/event").then(async ({ listen }) => {
      const subs = await Promise.all([
        listen("mail-changed", changed),
        listen("accounts-changed", () => {
          void client.invalidateQueries({ queryKey: mailKeys.accounts });
        }),
        // A `mailto:` link in a message (src-tauri/src/navigation.rs).
        listen<string>("compose-mailto", ({ payload }) => void composeMailto(payload)),
        listen<number[]>("reminders", ({ payload }) => {
          invalidateMail(client);
          void announceReminders(payload);
        }),
        listen<Target>("open-target", ({ payload }) => openTarget(payload, known.current)),
        // An appointment while the window is in front: the system would show nothing.
        listen<{ title: string; body: string; target: Target }>(
          "event-reminder",
          ({ payload: { title, body, target } }) =>
            toast(title, {
              description: body,
              duration: 60_000,
              closeButton: true,
              action: { label: "Apri", onClick: () => openTarget(target, known.current) },
            }),
        ),
        listen("devices-changed", () => {
          void client.invalidateQueries({ queryKey: ["devices"] });
        }),
        // Another device of the user's changed something: read again what is not mail.
        listen<{ mail: boolean; found: boolean }>("devices-applied", ({ payload }) => {
          if (payload.found)
            for (const key of [["ai", "events"], kindsKey, ["ai", "progress"]])
              void client.invalidateQueries({ queryKey: key });
          for (const key of [["settings"], ["compose"], ["calendar"], mailKeys.accounts])
            void client.invalidateQueries({ queryKey: key });
          if (payload.mail) invalidateMail(client);
        }),
        listen("drafts-changed", () => useCompose.getState().changed()),
        listen("message-sent", () => {
          useCompose.getState().changed();
          toast.success("Messaggio inviato", { duration: 2500 });
        }),
        listen<{ draftId: number | null; detail: string }>("change-refused", ({ payload }) => {
          const { draftId, detail } = payload;
          if (draftId === null) {
            toast.error("Il server ha rifiutato una modifica: l'ho annullata", {
              description: detail,
              duration: 10_000,
            });
            return;
          }
          toast.error("Messaggio non inviato", {
            description: detail,
            duration: Infinity,
            closeButton: true,
            action: { label: "Apri la bozza", onClick: () => void openDraft(draftId) },
          });
        }),
        // Cards of messages another device had read before they came here.
        listen("mail-found", () => {
          void client.invalidateQueries({ queryKey: ["ai", "events"] });
          void client.invalidateQueries({ queryKey: kindsKey });
        }),
        // The AI looked for events in a message, and may have written them.
        listen<{ messageId: number; threadId: number; added: string[] }>(
          "mail-events",
          ({ payload }) => {
            void client.invalidateQueries({ queryKey: eventsKey(payload.messageId) });
            void client.invalidateQueries({ queryKey: kindsKey });
            if (payload.added.length === 0) return;
            void client.invalidateQueries({ queryKey: ["calendar"] });
            toast.success(
              payload.added.length === 1
                ? `Nel calendario: ${payload.added[0]}`
                : `${payload.added.length} eventi nel calendario`,
              {
                description: "Li ho trovati in un messaggio",
                action: {
                  label: "Vedi",
                  onClick: () =>
                    openTarget({ kind: "thread", id: payload.threadId }, known.current),
                },
              },
            );
          },
        ),
        listen("calendar-changed", () => void client.invalidateQueries({ queryKey: ["calendar"] })),
        listen("contacts-changed", () => {
          void client.invalidateQueries({ queryKey: ["contacts"] });
          // Names and pictures of the recipients' suggestions.
          void client.invalidateQueries({ queryKey: ["compose", "addresses"] });
        }),
        listen("pim-status", () => void client.invalidateQueries({ queryKey: ["pim"] })),
        listen<SyncProgress>("sync-progress", ({ payload }) => {
          client.setQueryData<SyncProgress[]>(mailKeys.sync, (old = []) => {
            const rest = old.filter((p) => p.accountId !== payload.accountId);
            return payload.total === 0 ? rest : [...rest, payload];
          });
        }),
      ]);
      if (disposed) subs.forEach((u) => u());
      else unlisten.push(...subs);
    });
    mustListen(subscribe);
    return () => {
      disposed = true;
      if (pending) clearTimeout(pending);
      unlisten.forEach((u) => u());
    };
  }, [client]);
}

/** Reloads everything account-related after adding, editing or removing an account. */
export function refreshAccounts(client: QueryClient): Promise<void> {
  invalidateMail(client);
  return client.invalidateQueries({ queryKey: mailKeys.accounts });
}
