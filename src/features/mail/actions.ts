/**
 * Actions on conversations: archive, trash, read, star, labels (docs/UI_SPEC.md §4).
 * The backend applies them to the local database at once and sends them to the server on its
 * own, so the interface only asks, reloads and offers to undo.
 */
import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useMemo } from "react";
import { toast } from "sonner";

import type { AfterAction, CategoryScope, SwipeAction, ThreadAction } from "@/lib/bindings";
import { currentSettings } from "@/lib/settings";
import { api, openExternal } from "@/lib/tauri";

import { refreshDrafts } from "@/features/compose/data";

import { CATEGORY_INFO } from "./categories";
import { invalidateMail, mailKeys } from "./data";
import { listController } from "./list-controller";
import { snoozeWhen } from "./snooze";
import { useMail, type Undoable } from "./store";
import {
  personOf,
  type Category,
  type Folder,
  type FolderRole,
  type Message,
  type ThreadSummary,
} from "./types";

const EXIT_MS = 170;
/** From here on it is a bulk action, which may ask first. */
const BULK = 20;

/** Whether the conversations leave a view of this role after the action. */
export function leavesView(action: ThreadAction["kind"], role: FolderRole): boolean {
  switch (action) {
    case "archive":
      return role === "inbox" || role === "snoozed";
    case "trash":
      return role !== "trash";
    case "spam":
      return role !== "spam";
    case "toInbox":
      return role === "trash" || role === "spam";
    case "moveTo":
      return role === "inbox" || role === "snoozed" || role === "trash" || role === "spam";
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

const NOT_SPAM: [one: string, many: string] = [
  "Non è spam: tornata in arrivo",
  "conversazioni tornate in arrivo dallo spam",
];

/** The question before moving many of them away. */
const VERBS: Partial<Record<ThreadAction["kind"], [verb: string, rest: string]>> = {
  archive: ["Archivia", ""],
  trash: ["Cestina", ""],
  spam: ["Segnala", " come spam"],
  toInbox: ["Riporta", " nella posta in arrivo"],
  moveTo: ["Sposta", ""],
};

/** What makes sense in a folder: drafts and sent messages are not in the inbox. */
export function offered(role: FolderRole) {
  const mine = role === "drafts" || role === "sent";
  const away = role === "trash" || role === "spam";
  return {
    archive: !mine && !away,
    spam: !mine && role !== "spam",
    snooze: !away && role !== "drafts",
  };
}

export function doneMessage(
  kind: ThreadAction["kind"],
  n: number,
  role?: FolderRole,
): string | null {
  const text = kind === "toInbox" && role === "spam" ? NOT_SPAM : DONE[kind];
  return text && (n === 1 ? text[0] : `${n} ${text[1]}`);
}

/**
 * The conversation to open after `gone` leave: the next one or the one before, whichever there
 * is, or none to go back to the list.
 */
export function nextAfter(
  order: number[],
  gone: ReadonlySet<number>,
  then: AfterAction = "next",
): number | null {
  const last = order.findLastIndex((id) => gone.has(id));
  if (last < 0 || then === "list") return null;
  const next = order.slice(last + 1).find((id) => !gone.has(id));
  const previous = order.slice(0, last).findLast((id) => !gone.has(id));
  return (then === "next" ? (next ?? previous) : (previous ?? next)) ?? null;
}

async function undoLast(client: QueryClient, chosen?: Undoable) {
  const mail = useMail.getState();
  if (chosen) {
    // From a toast: that action may not be the last one.
    useMail.setState((s) => ({ undo: s.undo.filter((u) => u !== chosen) }));
  }
  const entry = chosen ?? mail.popUndo();
  if (!entry) {
    toast("Niente da annullare");
    return;
  }
  if (entry.toast !== null) toast.dismiss(entry.toast);
  try {
    if (entry.snoozed) await api.actions.unsnooze(entry.snoozed);
    else if (entry.category !== undefined) {
      if (!(await api.mail.undoCategory(entry.category))) throw new Error("too late");
    } else await api.actions.undo(entry.operations);
    if (!chosen) toast("Azione annullata", { duration: 1500 });
  } catch {
    toast.error("Non è stato possibile annullare");
  }
  invalidateMail(client);
  if (entry.category !== undefined) refreshLearned(client);
}

/** What the settings show of what the user taught. */
function refreshLearned(client: QueryClient) {
  void client.invalidateQueries({ queryKey: mailKeys.rules });
  void client.invalidateQueries({ queryKey: mailKeys.lessons });
}

/** Slides the rows out and opens the next conversation. */
function takeAway(client: QueryClient, threads: number[], animate = true) {
  const mail = useMail.getState();
  const gone = new Set(threads);
  if (animate) mail.setLeaving(gone);
  if (mail.selectedId !== null && gone.has(mail.selectedId)) {
    const { afterAction } = currentSettings(client).inbox;
    mail.select(nextAfter(listController.current?.ids() ?? [], gone, afterAction));
  }
}

/** Says what was done, with a way back. */
function offerUndo(
  client: QueryClient,
  message: string | null,
  what: Omit<Undoable, "toast">,
  description?: string,
) {
  const entry: Undoable = { ...what, toast: null };
  if (message)
    entry.toast = toast(message, {
      description,
      action: { label: "Annulla", onClick: () => void undoLast(client, entry) },
    });
  useMail.getState().pushUndo(entry);
}

/** "Ricorda dopo": out of the inbox until `until`. */
async function snooze(client: QueryClient, threads: number[], until: number) {
  if (threads.length === 0) return;
  const mail = useMail.getState();
  const leaves = listController.current?.role() === "inbox" && mail.search === null;
  if (leaves) takeAway(client, threads);
  if (threads.every((id) => mail.checked.has(id))) mail.setChecked([], null);
  try {
    await Promise.all([
      api.actions.snooze(threads, until),
      leaves ? new Promise((r) => setTimeout(r, EXIT_MS)) : null,
    ]);
    const n = threads.length;
    offerUndo(
      client,
      `${n === 1 ? "Te la ricordo" : `Ti ricordo ${n} conversazioni`} ${snoozeWhen(until)}`,
      { operations: [], snoozed: threads },
    );
  } catch {
    toast.error("Non è stato possibile impostare il promemoria");
  }
  invalidateMail(client);
  setTimeout(() => useMail.getState().setLeaving([]), 250);
}

/** Back in the inbox before its time. */
async function unsnooze(client: QueryClient, threads: number[]) {
  try {
    await api.actions.unsnooze(threads);
    toast(threads.length === 1 ? "Promemoria tolto" : "Promemoria tolti", { duration: 2000 });
  } catch {
    toast.error("Non è stato possibile togliere il promemoria");
  }
  invalidateMail(client);
}

async function run(
  client: QueryClient,
  threads: number[],
  action: ThreadAction,
  options: { role?: FolderRole; quiet?: boolean; animate?: boolean; sure?: boolean } = {},
) {
  if (threads.length === 0) return;
  const verb = VERBS[action.kind];
  if (
    verb &&
    !options.sure &&
    threads.length >= BULK &&
    currentSettings(client).general.confirmBulk
  ) {
    const n = threads.length.toLocaleString("it-IT");
    // As the question is about the folder of now, whatever is open when they answer.
    const role = options.role ?? listController.current?.role() ?? "custom";
    useMail.setState({
      confirm: {
        question: `${verb[0]} ${n} conversazioni${verb[1]}?`,
        verb: verb[0],
        run: () => void run(client, threads, action, { ...options, role, sure: true }),
      },
    });
    return;
  }
  const mail = useMail.getState();
  const role = options.role ?? listController.current?.role() ?? "custom";
  const leaves = leavesView(action.kind, role) && mail.search === null;
  if (leaves) takeAway(client, threads, options.animate !== false);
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
      offerUndo(client, doneMessage(action.kind, threads.length, role), { operations });
    }
  } catch {
    toast.error("Azione non riuscita");
  }
  invalidateMail(client);
  // Spam or not: the settings show what it taught.
  if (action.kind === "spam" || role === "spam")
    void client.invalidateQueries({ queryKey: mailKeys.lessons });
  // The rows are gone from the reloaded list; if one came back, it must be visible.
  setTimeout(() => useMail.getState().setLeaving([]), 250);
}

/** Moves conversations to a category; `similar` also teaches it for the next ones like them. */
export async function categorize(
  client: QueryClient,
  threads: number[],
  category: Category,
  scope: CategoryScope,
) {
  const where = CATEGORY_INFO[category].label;
  try {
    const { moved, undo } = await api.mail.setCategory(threads, category, scope);
    offerUndo(
      client,
      moved > 1 ? `${moved} conversazioni spostate in ${where}` : `Spostato in ${where}`,
      { operations: [], category: undo },
      scope === "similar" ? "Vale anche per i prossimi messaggi simili." : undefined,
    );
  } catch {
    toast.error("Non è stato possibile cambiare la categoria");
  }
  invalidateMail(client);
  refreshLearned(client);
}

/** Marks as read all the mail of a folder, or a category of it. `count` is for the question. */
async function readAll(
  client: QueryClient,
  folder: Folder,
  category: Category | null,
  count: number,
  sure = false,
) {
  if (!sure && count >= BULK && currentSettings(client).general.confirmBulk) {
    const what = category ? CATEGORY_INFO[category].label : folder.name;
    useMail.setState({
      confirm: {
        question: `Segnare come lette ${count.toLocaleString("it-IT")} conversazioni di «${what}»?`,
        verb: "Segna come lette",
        run: () => void readAll(client, folder, category, count, true),
      },
    });
    return;
  }
  try {
    const operations = await api.actions.readAll(folder.folderIds, category);
    if (operations.length > 0) offerUndo(client, "Segnate tutte come lette", { operations });
    else toast("Non c'era niente da leggere", { duration: 2000 });
  } catch {
    toast.error("Azione non riuscita");
  }
  invalidateMail(client);
}

/** Asks, then leaves the mailing list of a message, the way its sender says to. */
function unsubscribe(client: QueryClient, m: Message, account: string) {
  const { unsubscribe: list } = m;
  if (!list) return;
  const sender = personOf(m.from, true).name;
  const text = {
    oneClick: `Flymail chiede a ${list.to} di non scriverti più. Potrebbero volerci alcuni giorni.`,
    mail: `Flymail invia la richiesta a ${list.to} per posta, da ${account}. Potrebbero volerci alcuni giorni.`,
    page: `Si apre nel browser una pagina di ${list.to}: la disiscrizione si conferma lì.`,
  }[list.way];
  const go = async () => {
    try {
      const r = await api.mail.unsubscribe(m.id);
      switch (r.outcome) {
        case "done":
          toast.success(`Hai chiesto a «${sender}» di non scriverti più`);
          return;
        case "sending":
          toast(`Richiesta a «${sender}» in partenza`, {
            action: {
              label: "Annulla",
              onClick: () =>
                void api.compose
                  .cancelSend(r.draft)
                  .then((back) =>
                    back ? api.compose.discard(r.draft) : void toast("La richiesta è già partita"),
                  )
                  .then(() => refreshDrafts(client))
                  .catch(() => toast.error("Non è stato possibile annullare")),
            },
          });
          void refreshDrafts(client);
          return;
        case "page":
          openExternal(r.url);
          return;
        case "refused": {
          const { page } = r;
          toast.error(`${list.to} non ha accettato la richiesta`, {
            ...(page && {
              description: "Puoi provare dalla sua pagina.",
              action: { label: "Apri", onClick: () => openExternal(page) },
            }),
          });
        }
      }
    } catch {
      toast.error("La richiesta non è partita", {
        description: "Controlla la connessione e riprova tra poco.",
      });
    }
  };
  useMail.setState({
    confirm: {
      question: `Disiscriverti da «${sender}»?`,
      text,
      verb: list.way === "page" ? "Apri la pagina" : "Disiscriviti",
      run: () => void go(),
    },
  });
}

export function useMailActions() {
  const client = useQueryClient();
  return useMemo(
    () => ({
      run: (threads: number[], action: ThreadAction, options?: Parameters<typeof run>[3]) =>
        run(client, threads, action, options),
      undo: () => undoLast(client),
      categorize: (threads: number[], category: Category, scope: CategoryScope) =>
        categorize(client, threads, category, scope),
      readAll: (folder: Folder, category: Category | null, count: number) =>
        readAll(client, folder, category, count),
      unsubscribe: (m: Message, account: string) => unsubscribe(client, m, account),
      snooze: (threads: number[], until: number) => snooze(client, threads, until),
      unsnooze: (threads: number[]) => unsnooze(client, threads),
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
          case "snooze":
            setPicker({ kind: action, threads: one });
            return;
          case "none":
        }
      },
    }),
    [client],
  );
}
