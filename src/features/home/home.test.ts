import { describe, expect, it } from "vitest";

import { greeting, momentOf, summary } from "./greeting";

const at = (h: number) => new Date(2026, 2, 2, h).getTime();

describe("home", () => {
  it("greets by the time of day", () => {
    expect(greeting(at(8), "Niccolò Nannucci")).toBe("Buongiorno, Niccolò");
    expect(greeting(at(15), null)).toBe("Buon pomeriggio");
    expect(greeting(at(23), "a@b.it")).toBe("Buonasera");
    expect(momentOf(at(23))).toBe("night");
  });

  it("sums up the day", () => {
    expect(summary(0, 0)).toContain("Niente di urgente");
    expect(summary(1, 0)).toBe("Hai un messaggio da leggere.");
    expect(summary(3, 2)).toBe("Hai 3 messaggi da leggere e 2 impegni in arrivo.");
  });
});
