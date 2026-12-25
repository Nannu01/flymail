/** In-memory address books for the browser preview and the unit tests. */
import type { AddressBook, ContactFields_Serialize, Contact_Serialize } from "@/lib/bindings";
import { PEOPLE, prng } from "@/features/mail/fake-data";

import { NO_FIELDS } from "./fields";

const books: AddressBook[] = [
  { id: 1, accountId: 1, name: "Contatti", readOnly: false },
  { id: 2, accountId: 3, name: "Rubrica", readOnly: false },
];

const GIVEN =
  "Alice Andrea Beatrice Carlo Daniela Elena Fabio Giorgio Ilaria Jacopo Katia Lorenzo Martina Nicola Olga Paolo Quirino Roberta Stefano Teresa Ugo Valentina Walter Zoe".split(
    " ",
  );
const FAMILY =
  "Amato Barbieri Conti De_Luca Esposito Fontana Gallo Leone Marchetti Neri Orlando Pellegrini Rinaldi Santoro Testa Villa Zanetti".split(
    " ",
  );

let contacts: Contact_Serialize[] | null = null;
let nextId = 1;

const nameOf = (f: ContactFields_Serialize) =>
  `${f.givenName} ${f.familyName}`.trim() || f.organization || f.emails[0]?.value || "Senza nome";

function make(bookId: number, fields: ContactFields_Serialize): Contact_Serialize {
  return {
    id: nextId++,
    bookId,
    accountId: books.find((b) => b.id === bookId)!.accountId,
    displayName: nameOf(fields),
    fields,
    hasPhoto: false,
  };
}

function load(): Contact_Serialize[] {
  if (contacts) return contacts;
  const rand = prng(7);
  const phone = () => `+39 3${Math.floor(20 + rand() * 70)} ${Math.floor(1e6 + rand() * 9e6)}`;
  const known = PEOPLE.map((p, i) => {
    const [givenName = "", ...rest] = p.name.split(" ");
    return make(i % 3 === 0 ? 2 : 1, {
      ...NO_FIELDS,
      givenName,
      familyName: rest.join(" "),
      emails: [{ label: "home", value: p.email }],
      phones: [{ label: "mobile", value: phone() }],
      ...(i === 0
        ? { organization: "Politecnico di Torino", jobTitle: "Professore", birthday: "--05-14" }
        : {}),
    });
  });
  const others = Array.from({ length: 2000 }, () => {
    const givenName = GIVEN[Math.floor(rand() * GIVEN.length)]!;
    const familyName = FAMILY[Math.floor(rand() * FAMILY.length)]!.replace("_", " ");
    const email = `${givenName}.${familyName.replace(" ", "")}${Math.floor(rand() * 999)}@example.com`;
    return make(rand() < 0.7 ? 1 : 2, {
      ...NO_FIELDS,
      givenName,
      familyName,
      emails: [{ label: "work", value: email.toLowerCase() }],
      phones: rand() < 0.6 ? [{ label: "mobile", value: phone() }] : [],
    });
  });
  // The same person in two books.
  const twin = make(2, { ...known[1]!.fields, phones: [{ label: "work", value: phone() }] });
  contacts = [...known, twin, ...others];
  return contacts;
}

export const mockContacts = {
  books: () => books,
  list: () => [...load()],
  save(id: number | null, book: number, fields: ContactFields_Serialize): number {
    if (id === null) {
      const c = make(book, fields);
      load().push(c);
      return c.id;
    }
    contacts = load().map((c) => (c.id === id ? { ...c, fields, displayName: nameOf(fields) } : c));
    return id;
  },
  remove(id: number) {
    contacts = load().filter((c) => c.id !== id);
  },
};
