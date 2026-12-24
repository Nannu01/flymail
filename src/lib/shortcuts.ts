/** Keyboard shortcuts: the list, how keys are written, and the user's changes
 * (docs/UI_SPEC.md §16). `mod` is ⌘ on macOS and Ctrl elsewhere. */
import type { Shortcut } from "@/lib/bindings";

import { isMac } from "./platform";

export type ShortcutScope = "Globale" | "Lista" | "Lettura" | "Composizione";
type Definition = { scope: ShortcutScope; label: string; keys: string[] };

export const SHORTCUTS = {
  compose: { scope: "Globale", label: "Scrivi", keys: ["c"] },
  search: { scope: "Globale", label: "Cerca", keys: ["/", "mod+f"] },
  sectionMail: { scope: "Globale", label: "Posta", keys: ["mod+shift+1"] },
  sectionCalendar: { scope: "Globale", label: "Calendario", keys: ["mod+shift+2"] },
  sectionContacts: { scope: "Globale", label: "Contatti", keys: ["mod+shift+3"] },
  goInbox: { scope: "Globale", label: "Vai a Posta in arrivo", keys: ["g i"] },
  goStarred: { scope: "Globale", label: "Vai a Speciali", keys: ["g s"] },
  goDrafts: { scope: "Globale", label: "Vai a Bozze", keys: ["g d"] },
  goSent: { scope: "Globale", label: "Vai a Inviati", keys: ["g t"] },
  goAll: { scope: "Globale", label: "Vai a Tutti i messaggi", keys: ["g a"] },
  settings: { scope: "Globale", label: "Impostazioni", keys: ["mod+,"] },
  sidebar: { scope: "Globale", label: "Comprimi la barra laterale", keys: ["mod+\\"] },
  help: { scope: "Globale", label: "Elenco delle scorciatoie", keys: ["?"] },
  next: { scope: "Lista", label: "Successivo", keys: ["j", "arrowdown"] },
  previous: { scope: "Lista", label: "Precedente", keys: ["k", "arrowup"] },
  open: { scope: "Lista", label: "Apri", keys: ["enter", "o"] },
  check: { scope: "Lista", label: "Seleziona", keys: ["x"] },
  checkAll: { scope: "Lista", label: "Seleziona tutti", keys: ["mod+a"] },
  archive: { scope: "Lista", label: "Archivia", keys: ["e"] },
  trash: { scope: "Lista", label: "Cestina", keys: ["#", "delete", "backspace"] },
  move: { scope: "Lista", label: "Sposta in…", keys: ["v"] },
  label: { scope: "Lista", label: "Etichetta…", keys: ["l"] },
  snooze: { scope: "Lista", label: "Ricorda dopo…", keys: ["b"] },
  star: { scope: "Lista", label: "Speciale", keys: ["s"] },
  unread: { scope: "Lista", label: "Segna come non letto", keys: ["shift+u"] },
  read: { scope: "Lista", label: "Segna come letto", keys: ["shift+i"] },
  nextSection: { scope: "Lista", label: "Sezione successiva", keys: ["tab"] },
  previousSection: { scope: "Lista", label: "Sezione precedente", keys: ["shift+tab"] },
  undo: { scope: "Lista", label: "Annulla l'ultima azione", keys: ["z", "mod+z"] },
  back: { scope: "Lista", label: "Deseleziona, torna alla lista", keys: ["escape"] },
  reply: { scope: "Lettura", label: "Rispondi", keys: ["r"] },
  replyAll: { scope: "Lettura", label: "Rispondi a tutti", keys: ["a"] },
  forward: { scope: "Lettura", label: "Inoltra", keys: ["f"] },
  nextMessage: { scope: "Lettura", label: "Messaggio successivo", keys: ["n"] },
  previousMessage: { scope: "Lettura", label: "Messaggio precedente", keys: ["p"] },
  send: { scope: "Composizione", label: "Invia", keys: ["mod+enter"] },
  fullScreen: { scope: "Composizione", label: "Schermo intero", keys: ["mod+shift+f"] },
  minimize: { scope: "Composizione", label: "Riduci a pillola", keys: ["mod+shift+m"] },
  template: { scope: "Composizione", label: "Inserisci un modello", keys: ["mod+shift+t"] },
  discard: { scope: "Composizione", label: "Elimina la bozza", keys: ["mod+shift+d"] },
  closeCompose: {
    scope: "Composizione",
    label: "Chiudi (la bozza resta)",
    keys: ["escape"],
  },
} as const satisfies Record<string, Definition>;

export type ShortcutId = keyof typeof SHORTCUTS;
export const SHORTCUT_IDS = Object.keys(SHORTCUTS) as ShortcutId[];

type KeyLike = Pick<KeyboardEvent, "key" | "code" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey">;

/** How a key press is written: `e`, `shift+u`, `mod+shift+f`, `#`. Null for bare modifiers. */
export function keyOf(e: KeyLike): string | null {
  if (["Shift", "Control", "Alt", "Meta", "CapsLock", "Dead"].includes(e.key)) return null;
  const mod = e.metaKey || e.ctrlKey;
  let key = e.key.toLowerCase();
  // Shift and Alt change the symbol on some layouts: with a modifier, the physical digit.
  if (mod && /^Digit\d$/.test(e.code)) key = e.code.slice(5);
  if (key === " ") key = "space";
  // `#` and `?` need Shift or Alt on one layout and not on another: the symbol says it all.
  const symbol = key.length === 1 && !/[\p{L}\d]/u.test(key);
  return [mod && "mod", e.altKey && !symbol && "alt", e.shiftKey && !symbol && "shift", key]
    .filter(Boolean)
    .join("+");
}

/** Keys of an action: the user's, or the default ones. */
export function keysFor(id: ShortcutId, custom: Shortcut[]): readonly string[] {
  const mine = custom.find((c) => c.action === id);
  if (mine) return mine.keys ? [mine.keys] : [];
  return SHORTCUTS[id].keys;
}

/** Key → actions, since one key can mean different things in the list and while writing. */
export function shortcutMap(custom: Shortcut[]): Map<string, ShortcutId[]> {
  const map = new Map<string, ShortcutId[]>();
  for (const id of SHORTCUT_IDS) {
    for (const k of keysFor(id, custom)) map.set(k, [...(map.get(k) ?? []), id]);
  }
  return map;
}

/** Another action of the same context that already uses these keys. */
export function conflict(id: ShortcutId, keys: string, custom: Shortcut[]): ShortcutId | null {
  const compose = (x: ShortcutId) => SHORTCUTS[x].scope === "Composizione";
  return (
    SHORTCUT_IDS.find(
      (x) => x !== id && compose(x) === compose(id) && keysFor(x, custom).includes(keys),
    ) ?? null
  );
}

const NAMES: Record<string, string> = {
  arrowdown: "↓",
  arrowup: "↑",
  arrowleft: "←",
  arrowright: "→",
  enter: "Invio",
  escape: "Esc",
  delete: "Canc",
  backspace: "⌫",
  tab: "Tab",
  space: "Spazio",
};

/** For the eyes: `mod+shift+f` → `⌘⇧F` or `Ctrl+Maiusc+F`. */
export function displayKeys(keys: string, mac = isMac): string {
  const one = (combo: string) => {
    const parts = combo.split(/\+(?=.)/);
    const names = parts.map((p) => {
      if (p === "mod") return mac ? "⌘" : "Ctrl";
      if (p === "shift") return mac ? "⇧" : "Maiusc";
      if (p === "alt") return mac ? "⌥" : "Alt";
      return NAMES[p] ?? p.toUpperCase();
    });
    return names.join(mac ? "" : "+");
  };
  return keys.split(" ").map(one).join(" poi ");
}
