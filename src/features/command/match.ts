/** Finds commands by what the user types, whatever the accents and the order of the words. */
import type { LucideIcon } from "lucide-react";

import { plain } from "@/features/contacts/people";
import type { ShortcutId } from "@/lib/shortcuts";

export type CommandItem = {
  id: string;
  label: string;
  /** Shown as it is, instead of an icon. */
  visual?: React.ReactNode;
  icon?: LucideIcon;
  /** The AI does it: the only one with a color. */
  magic?: boolean;
  /** It happens in the window of the commander, which stays open. */
  stays?: boolean;
  /** Other words it can be found by. */
  words?: string;
  hint?: string;
  shortcut?: ShortcutId;
  /** Only when looked for: it would make the list too long. */
  onSearch?: boolean;
  run: () => void;
};
export type CommandGroup = { heading: string; items: CommandItem[] };

/** Lower is better; `null` if it does not match. */
export function score(item: Pick<CommandItem, "label" | "words">, query: string): number | null {
  const words = plain(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return 0;
  const label = plain(item.label);
  const all = `${label} ${plain(item.words ?? "")}`;
  if (!words.every((w) => all.includes(w))) return null;
  if (label.startsWith(words.join(" "))) return 0;
  const begins = (w: string) => label.startsWith(w) || label.includes(` ${w}`);
  if (words.every(begins)) return 1;
  return words.every((w) => label.includes(w)) ? 2 : 3;
}

/** The groups that have something to show, the best matches first. */
export function filterCommands(groups: CommandGroup[], query: string): CommandGroup[] {
  if (plain(query) === "")
    return groups
      .map((g) => ({ ...g, items: g.items.filter((i) => !i.onSearch) }))
      .filter((g) => g.items.length > 0);
  return groups
    .map((g) => {
      const found = g.items
        .map((item) => ({ item, rank: score(item, query) }))
        .filter((x): x is { item: CommandItem; rank: number } => x.rank !== null)
        .sort((a, b) => a.rank - b.rank);
      return { heading: g.heading, best: found[0]?.rank ?? 9, items: found.map((x) => x.item) };
    })
    .filter((g) => g.items.length > 0)
    .sort((a, b) => a.best - b.best)
    .map(({ heading, items }) => ({ heading, items: items.slice(0, 12) }));
}
