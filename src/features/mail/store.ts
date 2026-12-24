/** UI state of the mail section (selection, filters, open dialogs). Data lives in `data.ts`. */
import { create } from "zustand";

import type { Category } from "./types";

export type Section = "mail" | "calendar" | "contacts";
export type QuickFilter = "all" | "unread" | "attachments";

type MailState = {
  section: Section;
  /** Key of the open folder (`all:inbox`, `3:42`…; see `Folder.key`). */
  folderId: string;
  selectedId: number | null;
  filter: QuickFilter;
  /** Smart Inbox: the category tab, or the section opened with "Mostra tutti". */
  category: Category | null;
  /** Text in the search field; `null` when the search is closed. */
  search: string | null;
  settingsOpen: boolean;
  /** Section shown when the settings open (e.g. "updates" from the update toast). */
  settingsSection: string | null;
  /** The add-account wizard; `reconnect` is the account to sign in again. */
  wizard: { open: boolean; reconnect: number | null };
  setSection: (s: Section) => void;
  setFolder: (id: string) => void;
  select: (id: number | null) => void;
  setFilter: (f: QuickFilter) => void;
  setCategory: (c: Category | null) => void;
  setSearch: (text: string | null) => void;
  setSettingsOpen: (open: boolean, section?: string) => void;
  openWizard: (reconnect?: number) => void;
  closeWizard: () => void;
};

export const useMail = create<MailState>((set) => ({
  section: "mail",
  folderId: "all:inbox",
  selectedId: null,
  filter: "all",
  category: null,
  search: null,
  settingsOpen: false,
  settingsSection: null,
  wizard: { open: false, reconnect: null },
  setSection: (section) => set({ section }),
  setFolder: (folderId) =>
    set({ folderId, selectedId: null, section: "mail", category: null, search: null }),
  select: (selectedId) => set({ selectedId }),
  setFilter: (filter) => set({ filter }),
  setCategory: (category) => set({ category }),
  setSearch: (search) => set({ search }),
  setSettingsOpen: (settingsOpen, section) =>
    set({ settingsOpen, settingsSection: section ?? null }),
  openWizard: (reconnect) => set({ wizard: { open: true, reconnect: reconnect ?? null } }),
  closeWizard: () => set({ wizard: { open: false, reconnect: null } }),
}));
