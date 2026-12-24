/** UI-side mail types, built from the backend's (generated bindings in `@/lib/bindings`). */
import type {
  Account_Serialize,
  Address_Serialize,
  Attachment_Serialize,
  Category,
  Message_Serialize,
  MessageBody,
  SyncProgress,
  Thread_Serialize,
  ThreadDetail_Serialize,
} from "@/lib/bindings";
import type { AttachmentKind } from "@/lib/attachments";
import type { AccountColor } from "@/lib/colors";

export type { Category, MessageBody, SyncProgress };
export type Address = Address_Serialize;
export type Attachment = Attachment_Serialize;
export type BackendThread = Thread_Serialize;
export type Message = Message_Serialize;
export type ThreadDetail = ThreadDetail_Serialize;

export type AccountStatus = "syncing" | "ok" | "offline" | "error" | "auth_required";

export type Account = Omit<Account_Serialize, "color" | "status"> & {
  color: AccountColor;
  status: AccountStatus;
  /** Legacy TLS compatibility mode (phase 4 accounts). */
  legacy: boolean;
};

export type FolderRole =
  | "inbox"
  | "snoozed"
  | "starred"
  | "important"
  | "drafts"
  | "sent"
  | "all"
  | "archive"
  | "trash"
  | "spam"
  | "custom";

/** A folder as the sidebar shows it: one account's label or a unified view of a role. */
export type Folder = {
  /** `all:<role>` (unified) or `<accountId>:<backend folder id>`. */
  key: string;
  accountId: number | null;
  role: FolderRole;
  name: string;
  color: string | null;
  unread: number;
  total: number;
  /** Backend folders whose threads this view lists. */
  folderIds: number[];
};

export type Person = { name: string; email: string; brand?: boolean };

export type AttachmentPreview = { name: string; kind: AttachmentKind; size: number };

export type ThreadSummary = {
  id: number;
  accountId: number;
  subject: string;
  snippet: string;
  participants: Person[];
  messageCount: number;
  lastMessageAt: number;
  unread: boolean;
  starred: boolean;
  hasInvite: boolean;
  category: Category;
  attachmentCount: number;
  attachments: AttachmentPreview[];
  /** "Ricorda dopo": when it comes back to the inbox, or came back if `reminded`. */
  snoozedUntil: number | null;
  reminded: boolean;
  /** Place in the lists: a reminder counts as new when it comes back. */
  listedAt: number;
};

/** A display name for an address: its name, or the part before `@`. */
export function personOf(a: Address | null | undefined, brand = false): Person {
  if (!a) return { name: "(sconosciuto)", email: "" };
  const name = a.name?.trim() || a.email.split("@")[0] || a.email;
  return { name, email: a.email, brand };
}

export function listedAt(t: BackendThread): number {
  return t.reminded ? Math.max(t.lastMessageAt, t.snoozedUntil ?? 0) : t.lastMessageAt;
}

export function toSummary(t: BackendThread): ThreadSummary {
  // Services and newsletters get the rounded-square avatar (docs/UI_SPEC.md §7).
  const brand = t.category !== "people";
  return {
    id: t.id,
    accountId: t.accountId,
    subject: t.subject || "(nessun oggetto)",
    snippet: t.snippet,
    participants: t.participants.length
      ? t.participants.map((p) => personOf(p, brand))
      : [personOf(null)],
    messageCount: t.messageCount,
    lastMessageAt: t.lastMessageAt,
    unread: t.unreadCount > 0,
    starred: t.starred,
    hasInvite: t.hasInvite,
    category: t.category,
    attachmentCount: t.attachmentCount,
    attachments: t.attachments,
    snoozedUntil: t.snoozedUntil,
    reminded: t.reminded,
    listedAt: listedAt(t),
  };
}
