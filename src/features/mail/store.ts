/** UI state of the mail section (selection, filters, open dialogs). Data lives in `data.ts`. */
import { create } from "zustand";

import type { AccountElsewhere_Serialize, Unsubscribe } from "@/lib/bindings";

import type { Category, Message } from "./types";

export type Section = "home" | "mail" | "calendar" | "contacts";
/** What the picker window chooses for some conversations. */
export type Picker = { kind: "move" | "label" | "category" | "snooze"; threads: number[] };
/** An action that can be taken back. */
export type Undoable = {
  operations: number[];
  toast: string | number | null;
  /** Conversations put off with "Ricorda dopo". */
  snoozed?: number[];
  /** A change of category. */
  category?: number;
};
/** The mailing list the user is about to leave (`unsubscribe.tsx`). */
export type Leaving = {
  /** Tells two requests apart. */
  key: number;
  message: Message;
  list: Unsubscribe;
  /** The address it writes to. */
  account: string;
};
/** A question before touching many conversations. */
export type BulkQuestion = {
  question: string;
  /** What will happen; by default, that it can be undone. */
  text?: string;
  verb: string;
  run: () => void;
};
export type CommanderMode = "commands" | "ai" | "search";
export type QuickFilter = "all" | "unread" | "attachments";

type MailState = {
  section: Section;
  /** Key of the open folder (`all:inbox`, `3:42`…; see `Folder.key`). */
  folderId: string;
  selectedId: number | null;
  /** Conversations ticked for a bulk action. */
  checked: ReadonlySet<number>;
  /** Where a Shift+click range starts. */
  anchor: number | null;
  /** Conversations on their way out of the list. */
  leaving: ReadonlySet<number>;
  picker: Picker | null;
  confirm: BulkQuestion | null;
  unsubscribing: Leaving | null;
  undo: Undoable[];
  filter: QuickFilter;
  /** Smart Inbox: the category tab, or the section opened with "Mostra tutti". */
  category: Category | null;
  /** Text in the search field; `null` when the search is closed. */
  search: string | null;
  settingsOpen: boolean;
  /** Section shown when the settings open (e.g. "updates" from the update toast). */
  settingsSection: string | null;
  /** Label of the setting to point at. */
  setting: string | null;
  /** The window of ⌘K, ⌘J and ⌘F: who is listening in it, and the text it opens with. */
  commander: { open: boolean; text: string; mode: CommanderMode };
  /** The add-account wizard; `reconnect` is the account to sign in again. */
  wizard: { open: boolean; reconnect: number | null; from: AccountElsewhere_Serialize | null };
  setSection: (s: Section) => void;
  setFolder: (id: string) => void;
  select: (id: number | null) => void;
  toggleChecked: (id: number) => void;
  setChecked: (ids: Iterable<number>, anchor?: number | null) => void;
  setLeaving: (ids: Iterable<number>) => void;
  setPicker: (p: Picker | null) => void;
  pushUndo: (u: Undoable) => void;
  popUndo: () => Undoable | undefined;
  setFilter: (f: QuickFilter) => void;
  setCategory: (c: Category | null) => void;
  setSearch: (text: string | null) => void;
  setSettingsOpen: (open: boolean, section?: string, setting?: string) => void;
  setCommander: (open: boolean, text?: string, mode?: CommanderMode) => void;
  /** `from` is an account another device has: only its sign-in is missing. */
  openWizard: (reconnect?: number, from?: AccountElsewhere_Serialize) => void;
  closeWizard: () => void;
};

const NONE: ReadonlySet<number> = new Set();

export const useMail = create<MailState>((set, get) => ({
  section: "mail",
  folderId: "all:inbox",
  selectedId: null,
  checked: NONE,
  anchor: null,
  leaving: NONE,
  picker: null,
  confirm: null,
  unsubscribing: null,
  undo: [],
  filter: "all",
  category: null,
  search: null,
  settingsOpen: false,
  settingsSection: null,
  setting: null,
  commander: { open: false, text: "", mode: "commands" },
  wizard: { open: false, reconnect: null, from: null },
  setSection: (section) => set({ section }),
  setFolder: (folderId) =>
    set({
      folderId,
      selectedId: null,
      checked: NONE,
      anchor: null,
      section: "mail",
      category: null,
      search: null,
    }),
  select: (selectedId) => set({ selectedId, anchor: selectedId }),
  toggleChecked: (id) =>
    set((s) => {
      const checked = new Set(s.checked);
      if (!checked.delete(id)) checked.add(id);
      return { checked, anchor: id };
    }),
  setChecked: (ids, anchor) =>
    set((s) => ({ checked: new Set(ids), anchor: anchor === undefined ? s.anchor : anchor })),
  setLeaving: (ids) => set({ leaving: new Set(ids) }),
  setPicker: (picker) => set({ picker }),
  pushUndo: (u) => set((s) => ({ undo: [...s.undo.slice(-19), u] })),
  popUndo: () => {
    const last = get().undo.at(-1);
    if (last) set((s) => ({ undo: s.undo.slice(0, -1) }));
    return last;
  },
  setFilter: (filter) => set({ filter, checked: NONE }),
  setCategory: (category) => set({ category, checked: NONE }),
  setSearch: (search) => set({ search }),
  setSettingsOpen: (settingsOpen, section, setting) =>
    set({ settingsOpen, settingsSection: section ?? null, setting: setting ?? null }),
  setCommander: (open, text = "", mode) =>
    // While it closes it stays what it was.
    set((s) => ({
      commander: { open, text, mode: mode ?? (open ? "commands" : s.commander.mode) },
    })),
  openWizard: (reconnect, from) =>
    set({ wizard: { open: true, reconnect: reconnect ?? null, from: from ?? null } }),
  closeWizard: () => set({ wizard: { open: false, reconnect: null, from: null } }),
}));
