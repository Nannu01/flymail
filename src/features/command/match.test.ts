import { describe, expect, it } from "vitest";

import { filterCommands, score, type CommandGroup } from "./match";

const item = (label: string, extra = {}) => ({ id: label, label, run: () => {}, ...extra });
const groups: CommandGroup[] = [
  {
    heading: "Vai a",
    items: [item("Vai a Posta in arrivo"), item("Università", { onSearch: true })],
  },
  { heading: "Azioni", items: [item("Archivia", { words: "togli dalla posta" }), item("Cestina")] },
];

describe("commands", () => {
  it("shows everything but the long lists at first", () => {
    expect(filterCommands(groups, " ").map((g) => g.items.length)).toEqual([1, 2]);
  });

  it("finds by any word, without accents, best first", () => {
    expect(score(item("Vai a Posta in arrivo"), "posta vai")).toBe(1);
    expect(score(item("Archivia"), "arch")).toBe(0);
    expect(score(item("Archivia"), "cest")).toBeNull();
    expect(filterCommands(groups, "universita")[0]!.items[0]!.label).toBe("Università");
    // "Archivia" matches "posta" only through its other words: after the folder.
    expect(filterCommands(groups, "posta").map((g) => g.heading)).toEqual(["Vai a", "Azioni"]);
  });
});
