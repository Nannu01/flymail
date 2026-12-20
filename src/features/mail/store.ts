/** UI state of the mail section (selection, filters). Data will come from TanStack Query. */
import { useMemo } from "react";
import { create } from "zustand";

import { FAKE_ACCOUNTS, fakeFolders, generateThreads } from "./fake-data";
import type { ThreadSummary } from "./types";

export type Section = "mail" | "calendar" | "contacts";
export type QuickFilter = "all" | "unread" | "attachments";

const THREAD_COUNT = 50_000;

type MailState = {
  section: Section;
  folderId: string;
  selectedId: number | null;
  filter: QuickFilter;
  settingsOpen: boolean;
  /** Section shown when the settings open (e.g. "updates" from the update toast). */
  settingsSection: string | null;
  threads: ThreadSummary[];
  setSection: (s: Section) => void;
  setFolder: (id: string) => void;
  select: (id: number | null) => void;
  setFilter: (f: QuickFilter) => void;
  setSettingsOpen: (open: boolean, section?: string) => void;
  toggleRead: (id: number) => void;
  toggleStar: (id: number) => void;
  remove: (id: number) => void;
};

export const accounts = FAKE_ACCOUNTS;

export const useMail = create<MailState>((set) => ({
  section: "mail",
  folderId: "all:inbox",
  selectedId: null,
  filter: "all",
  settingsOpen: false,
  settingsSection: null,
  threads: generateThreads(THREAD_COUNT),
  setSection: (section) => set({ section }),
  setFolder: (folderId) => set({ folderId, selectedId: null, section: "mail" }),
  select: (selectedId) =>
    set((s) => ({
      selectedId,
      // Opening a thread marks it as read, as a real client would.
      threads:
        selectedId === null
          ? s.threads
          : s.threads.map((t) => (t.id === selectedId && t.unread ? { ...t, unread: false } : t)),
    })),
  setFilter: (filter) => set({ filter }),
  setSettingsOpen: (settingsOpen, section) =>
    set({ settingsOpen, settingsSection: section ?? null }),
  toggleRead: (id) =>
    set((s) => ({
      threads: s.threads.map((t) => (t.id === id ? { ...t, unread: !t.unread } : t)),
    })),
  toggleStar: (id) =>
    set((s) => ({
      threads: s.threads.map((t) => (t.id === id ? { ...t, starred: !t.starred } : t)),
    })),
  remove: (id) =>
    set((s) => ({
      threads: s.threads.filter((t) => t.id !== id),
      selectedId: s.selectedId === id ? null : s.selectedId,
    })),
}));

export function useFolders() {
  const threads = useMail((s) => s.threads);
  return useMemo(() => fakeFolders(threads), [threads]);
}
