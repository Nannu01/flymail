import { describe, expect, it } from "vitest";

import { NO_FIELDS } from "./fields";
import { mockContacts } from "./mock-contacts";
import { birthdayText, group, searchPeople, toPeople, type Contact } from "./people";

let id = 1;
const contact = (bookId: number, fields: Partial<Contact["fields"]>): Contact => ({
  id: id++,
  bookId,
  accountId: bookId,
  displayName: `${fields.givenName ?? ""} ${fields.familyName ?? ""}`.trim(),
  fields: { ...NO_FIELDS, ...fields },
  hasPhoto: false,
});
const mail = (value: string) => [{ label: "home", value }];

describe("people", () => {
  it("puts together the cards of the same person, and only those", () => {
    const list = [
      contact(1, { givenName: "Zoë", familyName: "Rossi", emails: mail("z@x.it") }),
      contact(2, { givenName: "Zoe", familyName: "Rossi" }),
      // Two people with the same name in one book, and two who share an address.
      contact(1, { givenName: "Mario", familyName: "Bianchi", emails: mail("casa@x.it") }),
      contact(1, { givenName: "Mario", familyName: "Bianchi", emails: mail("altro@x.it") }),
      contact(2, { givenName: "Anna", familyName: "Bianchi", emails: mail("casa@x.it") }),
    ];
    expect(group(list).map((g) => g.length)).toEqual([2, 1, 1, 1]);
  });

  it("sorts and searches without minding accents", () => {
    const list = [
      contact(1, { givenName: "Zoe", familyName: "Amato" }),
      contact(1, { givenName: "Èlia", familyName: "Rossi", phones: mail("+39 333 1234567") }),
      contact(1, { organization: "3 Italia" }),
    ];
    const people = toPeople(list, "given");
    expect(people.map((p) => p.letter)).toEqual(["E", "Z", "#"]);
    expect(toPeople(list, "family").map((p) => p.letter)).toEqual(["A", "R", "#"]);
    expect(searchPeople(people, "eli ros")).toHaveLength(1);
    expect(searchPeople(people, "3331234567")).toHaveLength(1);
  });

  it("searches thousands of people in an instant", () => {
    const people = toPeople(mockContacts.list(), "given");
    const before = performance.now();
    for (let i = 0; i < 10; i++) searchPeople(people, "rossi m");
    expect((performance.now() - before) / 10).toBeLessThan(20);
  });

  it("reads birthdays", () => {
    expect(birthdayText("--05-14")).toBe("14 maggio");
    expect(birthdayText("1999-05-14")).toBe("14 maggio 1999");
  });
});
