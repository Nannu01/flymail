/** The messages being written: which windows are open and how they are shown. */
import { toast } from "sonner";
import { create } from "zustand";

import { asParagraphs } from "@/features/ai/data";
import { useMail } from "@/features/mail/store";
import type { CommandError, DraftMode, Draft_Serialize } from "@/lib/bindings";
import { longDate } from "@/lib/format";
import { api } from "@/lib/tauri";

import { parseMailto, type Address } from "./addresses";
import { escapeHtml } from "./templates";

export type Draft = Draft_Serialize;
export type View = "popup" | "full" | "pill";
export type ComposeWindow = {
  draft: Draft;
  view: View;
  /** What a pill goes back to. */
  open: "popup" | "full";
  /** Just created: closed without writing anything, it leaves no draft behind. */
  fresh: boolean;
  /** Its text came with it and is not saved yet. */
  written: boolean;
  /** The current one, for the pill. */
  subject: string;
  /** Stacking order. */
  z: number;
};

type ComposeState = {
  windows: ComposeWindow[];
  /** Grows when the drafts changed in the backend (e.g. edited on Gmail's website). */
  revision: number;
  show: (draft: Draft, options?: { fresh?: boolean; full?: boolean; written?: boolean }) => void;
  minimizeAll: () => void;
  setView: (id: number, view: View) => void;
  raise: (id: number) => void;
  rename: (id: number, subject: string) => void;
  close: (id: number) => void;
  changed: () => void;
};

const top = (windows: ComposeWindow[]) => Math.max(0, ...windows.map((w) => w.z)) + 1;

export const useCompose = create<ComposeState>((set) => ({
  windows: [],
  revision: 0,
  show: (draft, { fresh = false, full = false, written = false } = {}) => {
    // From another app, or from a notification, while they were open.
    useMail.getState().setSettingsOpen(false);
    set((s) => {
      const z = top(s.windows);
      const open = full ? "full" : "popup";
      if (s.windows.some((w) => w.draft.id === draft.id)) {
        return {
          windows: s.windows.map((w) => (w.draft.id === draft.id ? { ...w, view: w.open, z } : w)),
        };
      }
      return {
        windows: [
          ...s.windows,
          { draft, view: open, open, fresh, written, subject: draft.subject, z },
        ],
      };
    });
  },
  minimizeAll: () => set((s) => ({ windows: s.windows.map((w) => ({ ...w, view: "pill" })) })),
  setView: (id, view) =>
    set((s) => ({
      windows: s.windows.map((w) =>
        w.draft.id === id
          ? { ...w, view, open: view === "pill" ? w.open : view, z: top(s.windows) }
          : w,
      ),
    })),
  raise: (id) =>
    set((s) => {
      const z = top(s.windows);
      const w = s.windows.find((x) => x.draft.id === id);
      if (!w || w.z === z - 1) return s;
      return { windows: s.windows.map((x) => (x === w ? { ...x, z } : x)) };
    }),
  rename: (id, subject) =>
    set((s) => ({ windows: s.windows.map((w) => (w.draft.id === id ? { ...w, subject } : w)) })),
  close: (id) => set((s) => ({ windows: s.windows.filter((w) => w.draft.id !== id) })),
  changed: () => set((s) => ({ revision: s.revision + 1 })),
}));

/** How to close each open window: it keeps the draft, or asks what to do with it. */
export const closers = new Map<number, (ask?: boolean) => void>();

export function composeError(e: unknown): string {
  switch ((e as CommandError | undefined)?.kind) {
    case "tooLarge":
      return "Gli allegati superano i 25 MB, il massimo per un messaggio.";
    case "accountUnavailable":
      return "L'account non è collegato: ricollegalo per scrivere.";
    case "network":
      return "Non riesco a raggiungere il server. Riprova tra poco.";
    case "notFound":
      return "La bozza non esiste più: forse è stata inviata o eliminata altrove.";
    case "invalid":
      return "Controlla i destinatari: un indirizzo non è valido, o il messaggio è già in partenza.";
    default:
      return "Qualcosa non ha funzionato. Riprova.";
  }
}

let fullScreen = false;
/** Setting "open full screen", kept here for the code outside React. */
export const setOpenFullScreen = (v: boolean) => {
  fullScreen = v;
};

type Source = { id: number; receivedAt: number };

export async function startCompose(
  options: {
    mode?: DraftMode;
    source?: Source;
    accountId?: number | null;
    to?: Address[];
    patch?: Partial<Pick<Draft, "cc" | "bcc" | "subject" | "bodyHtml" | "attachments">>;
    /** Written before the signature. */
    text?: string;
  } = {},
): Promise<void> {
  const { mode = "new", source, accountId = null, to = [], patch, text } = options;
  try {
    const draft = await api.compose.create(
      mode,
      source?.id ?? null,
      accountId,
      to,
      source ? longDate(source.receivedAt) : "",
    );
    const written = text && { bodyHtml: asParagraphs(text) + (draft.bodyHtml || "<p></p>") };
    useCompose
      .getState()
      .show({ ...draft, ...patch, ...written }, { fresh: true, full: fullScreen, written: !!text });
  } catch (e) {
    toast.error(composeError(e));
  }
}

export function composeMailto(href: string): Promise<void> {
  const m = parseMailto(href);
  return startCompose({
    to: m.to,
    patch: {
      cc: m.cc,
      bcc: m.bcc,
      ...(m.subject && { subject: m.subject }),
      ...(m.body && {
        bodyHtml: m.body
          .split(/\r?\n/)
          .map((line) => `<p>${escapeHtml(line)}</p>`)
          .join(""),
      }),
    },
  });
}

/** Opens in the editor a message of the Drafts folder. */
export async function openDraftMessage(message: number): Promise<void> {
  try {
    useCompose.getState().show(await api.compose.openMessage(message), { full: fullScreen });
  } catch (e) {
    toast.error(composeError(e));
  }
}

export async function openDraft(id: number): Promise<void> {
  try {
    useCompose.getState().show(await api.compose.get(id), { full: fullScreen });
  } catch (e) {
    toast.error(composeError(e));
  }
}

export async function cancelSend(id: number): Promise<void> {
  try {
    if (await api.compose.cancelSend(id)) await openDraft(id);
    else toast("Il messaggio è già partito");
  } catch (e) {
    toast.error(composeError(e));
  }
  useCompose.getState().changed();
}
