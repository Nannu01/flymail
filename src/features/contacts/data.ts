/** Contacts from the backend, and the state of their section. */
import { useQuery, type QueryClient } from "@tanstack/react-query";
import { useMemo } from "react";
import { create } from "zustand";

import { useMail } from "@/features/mail/store";
import { useSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";

import { toPeople } from "./people";

export const contactKeys = {
  all: ["contacts"] as const,
  list: ["contacts", "list"] as const,
  books: ["contacts", "books"] as const,
};

/** Everyone, in order. Shared, so that it is worked out once however many screens ask. */
export function usePeople() {
  const { sort } = useSettings().contacts;
  const q = useQuery({
    queryKey: contactKeys.list,
    queryFn: api.contacts.list,
    staleTime: Infinity,
  });
  const people = useMemo(() => toPeople(q.data ?? [], sort), [q.data, sort]);
  return { people, isLoading: q.isLoading };
}

export function useBooks() {
  return useQuery({ queryKey: contactKeys.books, queryFn: api.contacts.books }).data ?? [];
}

export function invalidateContacts(client: QueryClient) {
  void client.invalidateQueries({ queryKey: contactKeys.all });
}

type ContactsState = {
  /** A card of the person shown. */
  selected: number | null;
  /** The card being edited, or a new one (with an address to start from). */
  editing: { id: number | null; email?: string; name?: string } | null;
  query: string;
  /** Only this address book. */
  book: number | null;
  select: (id: number | null) => void;
  edit: (e: ContactsState["editing"]) => void;
  setQuery: (q: string) => void;
  setBook: (id: number | null) => void;
};

export const useContactsUi = create<ContactsState>((set) => ({
  selected: null,
  editing: null,
  query: "",
  book: null,
  select: (selected) => set({ selected, editing: null }),
  edit: (editing) => set({ editing }),
  setQuery: (query) => set({ query }),
  setBook: (book) => set({ book }),
}));

/** The messages exchanged with an address. */
export function showMessagesOf(email: string) {
  const mail = useMail.getState();
  mail.setSection("mail");
  mail.setSearch(`da:${email}`);
}
