/** One list of people out of every address book: order, search and duplicates. */
import type { ContactFields_Serialize, Contact_Serialize } from "@/lib/bindings";

export type Contact = Contact_Serialize;
/** A person, with the cards of the address books they are in. */
export type PersonCard = {
  /** Id of the first card. */
  id: number;
  name: string;
  cards: Contact[];
  emails: { label: string; value: string }[];
  phones: { label: string; value: string }[];
  /** What the search looks into. */
  text: string;
  sortKey: string;
  letter: string;
};

export function plain(s: string): string {
  return s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().trim();
}

const digits = (s: string) => s.replace(/\D/g, "").slice(-9);

function unique<T extends { value: string }>(list: T[], key: (v: string) => string): T[] {
  const seen = new Set<string>();
  return list.filter((x) => {
    const k = key(x.value);
    if (seen.has(k)) return false;
    seen.add(k);
    return true;
  });
}

const fullName = (f: ContactFields_Serialize) =>
  f.givenName && f.familyName ? plain(`${f.givenName} ${f.familyName}`) : "";

/**
 * Puts together the cards of the same person: the same full name in two address books, or in
 * one with an address or a number in common. An address alone is not enough, as some share it.
 */
export function group(contacts: Contact[]): Contact[][] {
  const groups: Contact[][] = [];
  const byName = new Map<string, Contact[][]>();
  for (const c of contacts) {
    const name = fullName(c.fields);
    const reach = new Set([
      ...c.fields.emails.map((e) => plain(e.value)),
      ...c.fields.phones.map((p) => digits(p.value)),
    ]);
    const same = (byName.get(name) ?? []).find(
      (g) =>
        g.every((x) => x.bookId !== c.bookId) ||
        g.some(
          (x) =>
            x.fields.emails.some((e) => reach.has(plain(e.value))) ||
            x.fields.phones.some((p) => reach.has(digits(p.value))),
        ),
    );
    if (name && same) {
      same.push(c);
      continue;
    }
    const g = [c];
    groups.push(g);
    if (name) byName.set(name, [...(byName.get(name) ?? []), g]);
  }
  return groups;
}

export function toPeople(contacts: Contact[], sort: "given" | "family"): PersonCard[] {
  const people = group(contacts).map((cards): PersonCard => {
    const f = cards[0]!.fields;
    const name = cards[0]!.displayName;
    const sorted =
      sort === "family" && f.familyName ? `${f.familyName} ${f.givenName}` : name || f.givenName;
    const sortKey = plain(sorted);
    const letter = /^[a-z]/.test(sortKey) ? sortKey[0]!.toUpperCase() : "#";
    const all = cards.map((c) => c.fields);
    return {
      id: cards[0]!.id,
      name,
      cards,
      emails: unique(
        all.flatMap((x) => x.emails),
        plain,
      ),
      phones: unique(
        all.flatMap((x) => x.phones),
        digits,
      ),
      text: plain(
        all
          .flatMap((x) => [
            x.givenName,
            x.familyName,
            x.nickname,
            x.organization,
            x.jobTitle,
            ...x.emails.map((e) => e.value),
            ...x.phones.map((p) => `${p.value} ${p.value.replace(/\D/g, "")}`),
          ])
          .concat(name)
          .join(" "),
      ),
      sortKey,
      letter,
    };
  });
  return people.sort(
    (a, b) =>
      Number(a.letter === "#") - Number(b.letter === "#") ||
      (a.sortKey < b.sortKey ? -1 : a.sortKey > b.sortKey ? 1 : a.id - b.id),
  );
}

/** Every word must be somewhere; names that begin with the first one come first. */
export function searchPeople(people: PersonCard[], query: string): PersonCard[] {
  const words = plain(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return people;
  const found = people.filter((p) => words.every((w) => p.text.includes(w)));
  const rank = (p: PersonCard) => {
    const name = plain(p.name);
    if (name.startsWith(words[0]!)) return 0;
    return name.includes(` ${words[0]}`) ? 1 : 2;
  };
  return found
    .map((p) => [rank(p), p] as const)
    .sort((a, b) => a[0] - b[0])
    .map(([, p]) => p);
}

const LABELS: Record<string, string> = {
  home: "Casa",
  work: "Lavoro",
  mobile: "Cellulare",
  cell: "Cellulare",
  main: "Principale",
  other: "Altro",
  school: "Scuola",
  "": "Altro",
};
export const labelText = (label: string) => LABELS[label.toLowerCase()] ?? label;

export function birthdayText(birthday: string): string {
  const m = /^(?:(\d{4})|-)-(\d\d)-(\d\d)$/.exec(birthday);
  if (!m) return birthday;
  const date = new Date(Number(m[1] ?? 2000), Number(m[2]) - 1, Number(m[3]));
  return new Intl.DateTimeFormat("it-IT", {
    day: "numeric",
    month: "long",
    ...(m[1] && { year: "numeric" }),
  }).format(date);
}
