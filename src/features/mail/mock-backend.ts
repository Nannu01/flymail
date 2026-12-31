/**
 * In-memory stand-in for the Rust mail commands, used when the UI runs in a plain browser
 * (Vite preview, unit tests). Same shapes as the real commands, built on the fake mailbox.
 */
import type {
  Account_Serialize,
  Category,
  CategoryChange,
  CategoryCount,
  CategoryRule,
  Lessons,
  CategoryScope,
  Cursor,
  FilePreview,
  Folder_Serialize,
  MessageBody,
  SearchFilter,
  LabelUse,
  SearchResults_Serialize,
  ThreadAction,
  Thread_Serialize,
  ThreadDetail_Serialize,
  ThreadListQuery_Deserialize,
  Unsubscribed,
} from "@/lib/bindings";

import { FAKE_ACCOUNTS, generateThreads, type FakeThread } from "./fake-data";

const THREAD_COUNT = 50_000;
/** What Google would give as the user's picture. */
const MOCK_FACE =
  "data:image/svg+xml," +
  encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96"><rect width="96" height="96" fill="#cfe3d4"/><circle cx="48" cy="38" r="18" fill="#7a5a44"/><path d="M12 96a36 32 0 0 1 72 0z" fill="#35574a"/></svg>`,
  );

/** Mock folder ids: account * 10 + role index. */
const ROLES = [
  ["inbox", "Posta in arrivo"],
  ["starred", "Speciali"],
  ["drafts", "Bozze"],
  ["sent", "Inviati"],
  ["all", "Tutti i messaggi"],
  ["trash", "Cestino"],
  ["spam", "Spam"],
  ["custom", "Università"],
] as const;

type MockState = {
  accounts: Account_Serialize[];
  threads: FakeThread[];
  folderOf: Map<number, Set<number>>;
};

let state: MockState | null = null;
const rules: CategoryRule[] = [];
const lessons: Lessons = {
  categories: [],
  spam: [{ sender: "vincite@premi-online.example", spam: true }],
};

function accountNumber(id: string): number {
  return FAKE_ACCOUNTS.findIndex((a) => a.id === id) + 1;
}

function folderId(account: number, role: (typeof ROLES)[number][0]): number {
  return account * 10 + ROLES.findIndex(([r]) => r === role);
}

function load(): MockState {
  if (state) return state;
  const threads = generateThreads(THREAD_COUNT);
  const folderOf = new Map<number, Set<number>>();
  for (const t of threads) {
    const acc = accountNumber(t.accountId);
    const set = new Set([folderId(acc, "all")]);
    if (t.folderRole === "inbox") set.add(folderId(acc, "inbox"));
    if (t.folderRole === "sent") set.add(folderId(acc, "sent"));
    if (t.starred) set.add(folderId(acc, "starred"));
    folderOf.set(t.id, set);
  }
  const accounts = FAKE_ACCOUNTS.map((a, i) => ({
    id: i + 1,
    provider: a.id === "gmail" ? "gmail" : "imap",
    email: a.email,
    displayName: "Niccolò",
    label: a.label,
    color: a.color,
    status: "ok",
    statusDetail: null,
    signatureNew: null,
    signatureReply: null,
    legacy: a.legacy,
    icon: "auto",
    photo: null,
    providerPhoto: a.id === "gmail" ? MOCK_FACE : null,
    services: { mail: true, calendar: true, contacts: true },
  }));
  state = { accounts, threads, folderOf };
  return state;
}

function toBackend(t: FakeThread): Thread_Serialize {
  return {
    id: t.id,
    accountId: accountNumber(t.accountId),
    subject: t.subject,
    snippet: t.snippet,
    participants: t.participants.map((p) => ({ name: p.name, email: p.email })),
    lastMessageAt: t.lastMessageAt,
    messageCount: t.messageCount,
    unreadCount: t.unread ? 1 : 0,
    starred: t.starred,
    hasInvite: t.hasInvite,
    attachmentCount: t.attachments.length,
    attachments: t.attachments.slice(0, 2),
    category: t.category,
    snoozedUntil: putOff.get(t.id) ?? null,
    reminded: (putOff.get(t.id) ?? Infinity) <= Date.now(),
    waitingReply: waiting.has(t.id),
  };
}

function inFolders(t: FakeThread, folders: Set<number>): boolean {
  const away = (putOff.get(t.id) ?? 0) > Date.now() && !waiting.has(t.id);
  for (const f of load().folderOf.get(t.id) ?? [])
    if (folders.has(f) && !(away && ROLES[f % 10]![0] === "inbox")) return true;
  return false;
}

const escape = (s: string) =>
  s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

function mockCondition(
  operator: string | undefined,
  value: string,
): ((t: FakeThread) => boolean) | null {
  const from = (t: FakeThread) =>
    t.participants.some((p) => `${p.name} ${p.email}`.toLowerCase().includes(value));
  switch (operator) {
    case undefined:
      return (t) => from(t) || `${t.subject} ${t.snippet}`.toLowerCase().includes(value);
    case "from":
    case "da":
      return from;
    case "subject":
    case "oggetto":
      return (t) => t.subject.toLowerCase().includes(value);
    case "has":
    case "ha":
      if (value === "attachment" || value === "allegato") return (t) => t.attachments.length > 0;
      return (t) => t.attachments.some((a) => a.kind === value);
    case "is":
      if (value === "unread" || value === "nonletto") return (t) => t.unread;
      return value === "starred" || value === "speciale" ? (t) => t.starred : null;
    case "card":
      return (t) => t.id % 7 === value.length % 7;
    case "newer_than": {
      const days = { d: 1, m: 30, y: 365 }[value.at(-1)!] ?? 1;
      const from = Date.now() - parseInt(value) * days * 86_400_000;
      return (t) => t.lastMessageAt > from;
    }
    default:
      return null;
  }
}

/** Two pages with a line of text each: enough to see the viewer work. */
const MOCK_PDF = [
  "%PDF-1.4",
  "1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj",
  "2 0 obj<</Type/Pages/Kids[3 0 R 6 0 R]/Count 2>>endobj",
  "3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>>>endobj",
  "4 0 obj<</Length 51>>stream\nBT /F 28 Tf 72 740 Td (Prima pagina di prova) Tj ET\nendstream endobj",
  "5 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>endobj",
  "6 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 7 0 R/Resources<</Font<</F 5 0 R>>>>>>endobj",
  "7 0 obj<</Length 53>>stream\nBT /F 28 Tf 72 740 Td (Seconda pagina di prova) Tj ET\nendstream endobj",
  "trailer<</Root 1 0 R>>",
].join("\n");

type Snapshot = { id: number; unread: boolean; starred: boolean; folders: Set<number> };
const history = new Map<number, Snapshot[]>();
const putOff = new Map<number, number>();
/** Those put off until somebody answers. */
const waiting = new Set<number>();
/** How things were before each change of category. */
const corrections: {
  categories: Map<number, Category>;
  rules: CategoryRule[];
  lessons: Lessons["categories"];
}[] = [];

function applyAction(t: FakeThread, set: Set<number>, action: ThreadAction): void {
  const acc = accountNumber(t.accountId);
  const f = (role: (typeof ROLES)[number][0]) => folderId(acc, role);
  const label = (remote: string) => f(remote.toLowerCase() as (typeof ROLES)[number][0]);
  const leave = (...roles: (typeof ROLES)[number][0][]) => roles.forEach((r) => set.delete(f(r)));
  switch (action.kind) {
    case "archive":
      return leave("inbox");
    case "trash":
    case "spam":
      // A thrown away message shows up in no other folder, as in the real store.
      set.clear();
      set.add(f(action.kind));
      return;
    case "toInbox":
      leave("trash", "spam");
      set.add(f("inbox"));
      set.add(f("all"));
      return;
    case "read":
    case "unread":
      t.unread = action.kind === "unread";
      return;
    case "star":
    case "unstar":
      t.starred = action.kind === "star";
      if (t.starred) set.add(f("starred"));
      else leave("starred");
      return;
    case "moveTo":
      leave("inbox", "trash", "spam");
      set.add(label(action.label));
      set.add(f("all"));
      return;
    case "addLabel":
      set.add(label(action.label));
      return;
    case "removeLabel":
      set.delete(label(action.label));
  }
}

/** A message made of tables on a white page, as newsletters are. */
const mockNewsletter = (sender: string, text: string) => `
<style>.title{color:#111;font-size:22px;font-weight:700}.foot{color:#8a8f98;font-size:12px}</style>
<table width="100%" bgcolor="#f3f4f6" cellpadding="24"><tr><td align="center">
<table width="520" cellpadding="24" style="background-color:#ffffff;border:1px solid #e5e7eb">
<tr><td><div class="title">${escape(sender)}</div>
<p style="color:#333333">${escape(text)}</p>
<p style="background-color:#fff7ed;color:#9a3412;padding:12px">Offerta valida fino a domenica.</p>
<p><a href="https://example.com/apri" style="background-color:#1a73e8;color:#ffffff;padding:10px 18px;border-radius:6px;text-decoration:none">Scopri di più</a></p>
<p>Oppure leggi <a href="https://example.com/tutto">tutti i dettagli</a>.</p></td></tr>
<tr><td style="background-color:#111827;color:#f9fafb">Fatto a Torino</td></tr></table>
<p class="foot">Ricevi questa mail perché sei iscritto.</p></td></tr></table>`;

export const mockMail = {
  async act(ids: number[], action: ThreadAction): Promise<number[]> {
    const { threads, folderOf } = load();
    const wanted = new Set(ids);
    const before: Snapshot[] = [];
    for (const t of threads) {
      if (!wanted.has(t.id)) continue;
      const set = folderOf.get(t.id)!;
      before.push({ id: t.id, unread: t.unread, starred: t.starred, folders: new Set(set) });
      applyAction(t, set, action);
    }
    const op = history.size + 1;
    history.set(op, before);
    return [op];
  },

  async undo(operations: number[]): Promise<void> {
    const { threads, folderOf } = load();
    for (const op of [...operations].reverse()) {
      for (const s of history.get(op) ?? []) {
        const t = threads.find((x) => x.id === s.id)!;
        t.unread = s.unread;
        t.starred = s.starred;
        folderOf.set(s.id, s.folders);
      }
    }
  },

  async snooze(ids: number[], until: number): Promise<void> {
    for (const id of ids) {
      putOff.set(id, until);
      waiting.delete(id);
    }
  },

  async unsnooze(ids: number[]): Promise<void> {
    for (const id of ids) {
      putOff.delete(id);
      waiting.delete(id);
    }
  },

  async snoozed(): Promise<Thread_Serialize[]> {
    return load()
      .threads.filter((t) => (putOff.get(t.id) ?? 0) > Date.now())
      .sort((a, b) => putOff.get(a.id)! - putOff.get(b.id)!)
      .map(toBackend);
  },

  async labelsOf(ids: number[]): Promise<LabelUse[]> {
    const { folderOf } = load();
    const counts = new Map<string, number>();
    for (const id of ids) {
      for (const f of folderOf.get(id) ?? []) {
        const label = ROLES[f % 10]![0].toUpperCase();
        counts.set(label, (counts.get(label) ?? 0) + 1);
      }
    }
    return [...counts].map(([label, threads]) => ({ label, threads }));
  },

  async setAccountSignatures(
    id: number,
    signatureNew: number | null,
    signatureReply: number | null,
  ): Promise<void> {
    Object.assign(
      load().accounts.find((a) => a.id === id)!,
      { signatureNew, signatureReply },
    );
  },

  async updateAccount(id: number, change: Partial<Account_Serialize>): Promise<Account_Serialize> {
    const account = load().accounts.find((a) => a.id === id)!;
    Object.assign(account, change);
    return { ...account };
  },

  async orderAccounts(ids: number[]): Promise<void> {
    load().accounts.sort((a, b) => ids.indexOf(a.id) - ids.indexOf(b.id));
  },

  async listAccounts(): Promise<Account_Serialize[]> {
    // Copies, like the real backend: TanStack Query must see changes.
    return load().accounts.map((a) => ({ ...a }));
  },

  async listFolders(): Promise<Folder_Serialize[]> {
    const { accounts, threads, folderOf } = load();
    return accounts
      .filter((a) => a.services.mail)
      .flatMap((a) =>
        ROLES.map(([role, name]) => {
          const id = folderId(a.id, role);
          const inFolder = threads.filter(
            (t) => folderOf.get(t.id)?.has(id) && inFolders(t, new Set([id])),
          );
          return {
            id,
            accountId: a.id,
            remoteId: role.toUpperCase(),
            name,
            role,
            color: null,
            hidden: false,
            total: inFolder.length,
            unread: inFolder.filter((t) => t.unread).length,
          };
        }),
      );
  },

  async listThreads(q: ThreadListQuery_Deserialize): Promise<Thread_Serialize[]> {
    const folders = new Set(q.folders);
    const after = q.after;
    const out: Thread_Serialize[] = [];
    for (const t of load().threads) {
      if (
        after &&
        (t.lastMessageAt > after.at || (t.lastMessageAt === after.at && t.id >= after.id))
      )
        continue;
      if (!inFolders(t, folders)) continue;
      if (q.category && t.category !== q.category) continue;
      if (q.filter === "unread" && !t.unread) continue;
      if (q.filter === "read" && t.unread) continue;
      if (q.filter === "attachments" && t.attachments.length === 0) continue;
      out.push(toBackend(t));
      if (out.length >= q.limit) break;
    }
    return out;
  },

  async categoryCounts(folderIds: number[]): Promise<CategoryCount[]> {
    const folders = new Set(folderIds);
    const counts = new Map<string, CategoryCount>();
    for (const t of load().threads) {
      if (!inFolders(t, folders)) continue;
      const c = counts.get(t.category) ?? { category: t.category, total: 0, unread: 0 };
      c.total++;
      if (t.unread) c.unread++;
      counts.set(t.category, c);
    }
    return [...counts.values()];
  },

  async getThread(id: number): Promise<ThreadDetail_Serialize> {
    const t = load().threads.find((x) => x.id === id);
    if (!t) throw { kind: "notFound", message: "thread not found" };
    const thread = toBackend(t);
    const me = { name: "Niccolò", email: FAKE_ACCOUNTS.find((a) => a.id === t.accountId)!.email };
    const messages = Array.from({ length: t.messageCount }, (_, i) => {
      const last = i === t.messageCount - 1;
      const from = i % 2 === 0 || last ? t.participants[0]! : me;
      return {
        id: id * 100 + i,
        accountId: thread.accountId,
        threadId: id,
        subject: i === 0 ? t.subject : `Re: ${t.subject}`,
        from: { name: from.name, email: from.email },
        to: [me],
        cc: [],
        replyTo: [],
        receivedAt: t.lastMessageAt - (t.messageCount - 1 - i) * 3_600_000,
        snippet: t.snippet,
        isRead: !(last && t.unread),
        isStarred: t.starred,
        isDraft: false,
        hasCalendarInvite: false,
        unsubscribe:
          t.category === "newsletters"
            ? {
                way: id % 3 === 2 ? ("page" as const) : ("oneClick" as const),
                to: (t.participants[0]!.email.split("@")[1] ?? "").toLowerCase(),
              }
            : null,
        category: t.category,
        categorySource: "heuristic" as const,
        categoryReason: "heuristic:mock",
        attachments: last
          ? t.attachments.map((a, n) => ({
              id: id * 100 + n,
              messageId: id * 100 + i,
              filename: a.name,
              mimeType: "application/octet-stream",
              size: a.size,
              contentId: null,
              isInline: false,
              kind: a.kind,
            }))
          : [],
      };
    });
    return { thread, messages };
  },

  async setCategory(
    ids: number[],
    category: Category,
    scope: CategoryScope,
  ): Promise<CategoryChange> {
    const { threads } = load();
    const before = {
      categories: new Map<number, Category>(),
      rules: [...rules],
      lessons: [...lessons.categories],
    };
    let moved = 0;
    for (const id of ids) {
      const target = threads.find((t) => t.id === id);
      if (!target) continue;
      const sender = target.participants[0]!.email;
      const domain = sender.split("@")[1] ?? "";
      const matches = (t: FakeThread) => {
        const from = t.participants[0]!.email;
        if (scope === "message" || scope === "similar") return t.id === id;
        if (scope === "sender") return from === sender;
        return from.endsWith(`@${domain}`);
      };
      if (scope === "similar") {
        const subject =
          target.subject
            .toLowerCase()
            .match(/\p{L}{4,}/gu)
            ?.join(" ") ?? "";
        lessons.categories = lessons.categories.filter(
          (l) => l.sender !== sender || l.subject !== subject,
        );
        lessons.categories.unshift({ id: Date.now(), sender, subject, category });
      } else if (scope !== "message") {
        rules.unshift({
          id: rules.length + 1,
          scope,
          value: scope === "sender" ? sender : domain,
          category,
        });
      }
      for (const t of threads) {
        if (!matches(t)) continue;
        if (!before.categories.has(t.id)) before.categories.set(t.id, t.category);
        t.category = category;
        moved++;
      }
    }
    corrections.push(before);
    return { moved, undo: corrections.length - 1 };
  },

  async undoCategory(change: number): Promise<boolean> {
    const before = corrections[change];
    if (!before) return false;
    for (const t of load().threads) t.category = before.categories.get(t.id) ?? t.category;
    rules.splice(0, rules.length, ...before.rules);
    lessons.categories = before.lessons;
    return true;
  },

  async markAllRead(folderIds: number[], category: Category | null): Promise<number[]> {
    const folders = new Set(folderIds);
    const ids = load()
      .threads.filter(
        (t) => t.unread && inFolders(t, folders) && (category === null || t.category === category),
      )
      .map((t) => t.id);
    return ids.length === 0 ? [] : mockMail.act(ids, { kind: "read" });
  },

  async unsubscribe(message: number): Promise<Unsubscribed> {
    await new Promise((r) => setTimeout(r, 400));
    // Each of the ways it can end, to see them all in the preview.
    const n = Math.floor(message / 100) % 3;
    if (n === 0) return { outcome: "done" };
    if (n === 1) return { outcome: "refused", page: "https://example.com/preferenze" };
    return { outcome: "page", url: "https://example.com/preferenze" };
  },

  /** What an answered request would leave, without waiting for days. */
  waitReply(id: number, until: number): void {
    putOff.set(id, until);
    waiting.add(id);
  },

  /** A small part of the real syntax (`crates/store/src/search.rs`), enough for the preview. */
  async searchMail(
    query: string,
    after: Cursor | null,
    limit: number,
  ): Promise<SearchResults_Serialize> {
    const filters: SearchFilter[] = [];
    const ignored: string[] = [];
    const tests: ((t: FakeThread) => boolean)[] = [];
    for (const raw of query.split(/\s+/).filter(Boolean)) {
      const negated = raw.length > 1 && raw.startsWith("-");
      const [, operator, value = ""] = /^-?(\p{L}+):(.*)$/u.exec(raw) ?? [];
      const test = mockCondition(operator?.toLowerCase(), (value || raw).toLowerCase());
      if (operator && (!value || !test)) {
        ignored.push(raw);
        continue;
      }
      if (operator) filters.push({ raw, operator: operator.toLowerCase(), value, negated });
      if (test) tests.push((t) => test(t) !== negated);
    }
    const found = tests.length
      ? load().threads.filter(
          (t) =>
            (!after ||
              t.lastMessageAt < after.at ||
              (t.lastMessageAt === after.at && t.id < after.id)) &&
            tests.every((f) => f(t)),
        )
      : [];
    const page = found.slice(0, limit);
    const last = page[page.length - 1];
    return {
      threads: page.map(toBackend),
      next: last && found.length > limit ? { at: last.lastMessageAt, id: last.id } : null,
      filters,
      ignored,
    };
  },

  async previewAttachment(id: number): Promise<FilePreview> {
    const t = load().threads.find((x) => x.id === Math.floor(id / 100));
    const kind = t?.attachments[id % 100]?.kind;
    if (kind === "pdf") return { kind: "pdf", base64: btoa(MOCK_PDF) };
    if (kind === "text" || kind === "code")
      return { kind: "text", text: "Riga di prova\n".repeat(40), truncated: false };
    if (kind === "executable") return { kind: "suspicious", reason: "Il file è un programma." };
    return { kind: "unsupported" };
  },

  async listCategoryRules(): Promise<CategoryRule[]> {
    return [...rules];
  },

  async deleteCategoryRule(id: number): Promise<void> {
    const i = rules.findIndex((r) => r.id === id);
    if (i >= 0) rules.splice(i, 1);
  },

  listLessons: async (): Promise<Lessons> => ({ ...lessons }),
  forgetLesson(id: number) {
    lessons.categories = lessons.categories.filter((l) => l.id !== id);
  },
  forgetSpamLesson(sender: string) {
    lessons.spam = lessons.spam.filter((l) => l.sender !== sender);
  },

  async getMessageBody(id: number): Promise<MessageBody> {
    const t = load().threads.find((x) => x.id === Math.floor(id / 100));
    const sender = t?.participants[0]?.name.split(" ")[0] ?? "";
    const text = `Ciao,\n\n${t?.snippet ?? ""}\n\nSe hai domande scrivimi pure: trovi i dettagli su https://www.polito.it\n\nA presto,\n${sender}`;
    if (t && t.category !== "people")
      return {
        html: mockNewsletter(sender, t.snippet),
        plain: false,
        remoteImages: 0,
        imagesShown: false,
        trackersBlocked: 0,
      };
    return {
      html: `<div class="flymail-plain">${escape(text).replace(/\n/g, "<br>")}</div>`,
      plain: true,
      remoteImages: 0,
      imagesShown: false,
      trackersBlocked: 0,
    };
  },
};
