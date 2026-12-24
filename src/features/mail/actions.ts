/**
 * Actions on conversations: archive, trash, read, star, labels (docs/UI_SPEC.md §4).
 * The backend applies them to the local database at once and sends them to the server on its
 * own, so the interface only asks, reloads and offers to undo.
 */
import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useMemo } from "react";
import { toast } from "sonner";

import type { SwipeAction, ThreadAction } from "@/lib/bindings";
import { api } from "@/lib/tauri";

import { invalidateMail } from "./data";
import { listController } from "./list-controller";
import { useMail } from "./store";
import type { FolderRole, ThreadSummary } from "./types";

const EXIT_MS = 170;

/** Whether the conversations leave a view of this role after the action. */
export function leavesView(action: ThreadAction["kind"], role: FolderRole): boolean {
  switch (action) {
    case "archive":
      return role === "inbox";
    case "trash":
      return role !== "trash";
    case "spam":
      return role !== "spam";
    case "toInbox":
      return role === "trash" || role === "spam";
    case "moveTo":
      return role === "inbox" || role === "trash" || role === "spam";
    case "unstar":
      return role === "starred";
    default:
      return false;
  }
}

const DONE: Record<ThreadAction["kind"], [one: string, many: string] | null> = {
  archive: ["Conversazione archiviata", "conversazioni archiviate"],
  trash: ["Conversazione nel cestino", "conversazioni nel cestino"],
  spam: ["Segnalata come spam", "conversazioni segnalate come spam"],
  toInbox: ["Tornata nella posta in arrivo", "conversazioni tornate nella posta in arrivo"],
  moveTo: ["Conversazione spostata", "conversazioni spostate"],
  addLabel: ["Etichetta aggiunta", "conversazioni etichettate"],
  removeLabel: ["Etichetta tolta", "conversazioni senza più l'etichetta"],
  // Visible in the row itself: no message, but `z` undoes them too.
  read: null,
  unread: null,
  star: null,
  unstar: null,
};

export function doneMessage(kind: ThreadAction["kind"], n: number): string | null {
  const text = DONE[kind];
  return text && (n === 1 ? text[0] : `${n} ${text[1]}`);
}

/** The conversation to open after `gone` leave: the next one, or the one before. */
export function nextAfter(order: number[], gone: ReadonlySet<number>): number | null {
  const last = order.findLastIndex((id) => gone.has(id));
  if (last < 0) return null;
  return (
    order.slice(last + 1).find((id) => !gone.has(id)) ??
    order.slice(0, last).findLast((id) => !gone.has(id)) ??
    null
  );
}

async function undoLast(client: QueryClient, operations?: number[]) {
  const mail = useMail.getState();
  if (operations) {
    // From a toast: that action may not be the last one.
    useMail.setState((s) => ({ undo: s.undo.filter((u) => u.operations !== operations) }));
  }
  const entry = operations ? { operations, toast: null } : mail.popUndo();
  if (!entry) {
    toast("Niente da annullare");
    return;
  }
  if (entry.toast !== null) toast.dismiss(entry.toast);
  try {
    await api.actions.undo(entry.operations);
    if (!operations) toast("Azione annullata", { duration: 1500 });
  } catch {
    toast.error("Non è stato possibile annullare");
  }
  invalidateMail(client);
}

async function run(
  client: QueryClient,
  threads: number[],
  action: ThreadAction,
  options: { role?: FolderRole; quiet?: boolean; animate?: boolean } = {},
) {
  if (threads.length === 0) return;
  const mail = useMail.getState();
  const role = options.role ?? listController.current?.role() ?? "custom";
  const gone = new Set(threads);
  const leaves = leavesView(action.kind, role) && mail.search === null;
  if (leaves) {
    if (options.animate !== false) mail.setLeaving(gone);
    if (mail.selectedId !== null && gone.has(mail.selectedId)) {
      mail.select(nextAfter(listController.current?.ids() ?? [], gone));
    }
  }
  // Marking as read what is being opened, or a button on another row, keeps the selection.
  if (!options.quiet && threads.every((id) => mail.checked.has(id))) mail.setChecked([], null);
  try {
    const [operations] = await Promise.all([
      api.actions.run(threads, action),
      leaves && options.animate !== false
        ? new Promise((r) => setTimeout(r, EXIT_MS))
        : Promise.resolve(),
    ]);
    if (operations.length > 0 && !options.quiet) {
      const message = doneMessage(action.kind, threads.length);
      const id = message
        ? toast(message, {
            action: { label: "Annulla", onClick: () => void undoLast(client, operations) },
          })
        : null;
      useMail.getState().pushUndo({ operations, toast: id });
    }
  } catch {
    toast.error("Azione non riuscita");
  }
  invalidateMail(client);
  // The rows are gone from the reloaded list; if one came back, it must be visible.
  setTimeout(() => useMail.getState().setLeaving([]), 250);
}

export function useMailActions() {
  const client = useQueryClient();
  return useMemo(
    () => ({
      run: (threads: number[], action: ThreadAction, options?: Parameters<typeof run>[3]) =>
        run(client, threads, action, options),
      undo: () => undoLast(client),
      toggleRead: (t: ThreadSummary) => run(client, [t.id], { kind: t.unread ? "read" : "unread" }),
      toggleStar: (t: ThreadSummary) =>
        run(client, [t.id], { kind: t.starred ? "unstar" : "star" }),
      /** A swipe on a row. */
      swipe: (t: ThreadSummary, action: SwipeAction) => {
        const { setPicker } = useMail.getState();
        const one = [t.id];
        // The swipe already took the row away.
        const gone = { animate: false };
        switch (action) {
          case "toggleRead":
            return run(client, one, { kind: t.unread ? "read" : "unread" });
          case "toggleStar":
            return run(client, one, { kind: t.starred ? "unstar" : "star" });
          case "archive":
          case "trash":
          case "spam":
            return run(client, one, { kind: action }, gone);
          case "move":
          case "label":
          case "category":
            setPicker({ kind: action, threads: one });
            return;
          case "none":
        }
      },
    }),
    [client],
  );
}
