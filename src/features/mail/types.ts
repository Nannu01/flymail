/** UI-side mail types. In phase 2 they come from the backend (generated bindings). */
import type { AttachmentKind } from "@/lib/attachments";
import type { AccountColor } from "@/lib/colors";

export type Category = "people" | "communications" | "notifications" | "newsletters";

export type Account = {
  id: string;
  label: string;
  email: string;
  color: AccountColor;
  legacy: boolean;
};

export type FolderRole = "inbox" | "starred" | "drafts" | "sent" | "archive" | "trash" | "spam";

export type Folder = {
  id: string;
  accountId: string | null; // null = unified view
  role: FolderRole | "custom";
  name: string;
  unread: number;
};

export type Person = { name: string; email: string; brand?: boolean };

export type AttachmentPreview = { name: string; kind: AttachmentKind; size: number };

export type ThreadSummary = {
  id: number;
  accountId: string;
  folderRole: FolderRole;
  subject: string;
  snippet: string;
  participants: Person[];
  messageCount: number;
  lastMessageAt: number;
  unread: boolean;
  starred: boolean;
  hasInvite: boolean;
  category: Category;
  attachments: AttachmentPreview[];
};
