/** What changed in each version, from CHANGELOG.md (written for who uses the app). */
import changelog from "../../CHANGELOG.md?raw";

export const GROUPS = ["Novità", "Migliorie", "Cambiamenti", "Correzioni"] as const;
export const PLATFORMS = ["Android", "Mac", "Windows"] as const;
export type Platform = (typeof PLATFORMS)[number];

export type Note = {
  /** Empty when it is about all of them. */
  platforms: Platform[];
  text: string;
};
export type NoteGroup = { title: string; notes: Note[] };
export type Release = { version: string; date: string | null; groups: NoteGroup[] };

/** `- **Mac e Windows**: text` */
function parseNote(line: string): Note {
  const m = /^\*\*([^*]+)\*\*:\s*(.+)$/.exec(line);
  const names = m?.[1]!.split(/\s*,\s*|\s+e\s+/) ?? [];
  const platforms = PLATFORMS.filter((p) => names.includes(p));
  if (!m || platforms.length !== names.length) return { platforms: [], text: line };
  return { platforms, text: m[2]!.charAt(0).toUpperCase() + m[2]!.slice(1) };
}

/** The groups of one version. Text that is not in the format gives none. */
export function parseGroups(text: string): NoteGroup[] {
  const groups: NoteGroup[] = [];
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (line.startsWith("### ")) groups.push({ title: line.slice(4), notes: [] });
    else if (line.startsWith("- ")) groups.at(-1)?.notes.push(parseNote(line.slice(2)));
  }
  return groups.filter((g) => g.notes.length > 0);
}

export function parseChangelog(text: string): Release[] {
  return text
    .split(/^## /m)
    .slice(1)
    .map((section) => {
      const [title = "", ...rest] = section.split("\n");
      const [version = "", date = null] = title.trim().split(/\s+—\s+/);
      return { version, date, groups: parseGroups(rest.join("\n")) };
    });
}

/** The latest first. */
export const RELEASES = parseChangelog(changelog);

const SEEN = "flymail.version-seen";

/**
 * True once, the first time a version runs after another one. `used`: the app was already in
 * use, which tells an update from a first installation when no version was ever noted.
 */
export function justUpdated(version: string, used: boolean): boolean {
  const before = localStorage.getItem(SEEN);
  if (before === version) return false;
  localStorage.setItem(SEEN, version);
  return before !== null || used;
}
