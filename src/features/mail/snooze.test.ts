import { snoozeChoices, snoozeWhen } from "./snooze";

const labels = (now: Date) => snoozeChoices(now).map((c) => c.label);

describe("snooze", () => {
  it("proposes times that make sense for the moment", () => {
    // Wednesday 23 December 2026, 10:30.
    const wednesday = new Date(2026, 11, 23, 10, 30);
    expect(labels(wednesday)).toEqual([
      "Tra due ore",
      "Stasera",
      "Domani mattina",
      "Nel fine settimana",
      "Lunedì mattina",
      "Tra una settimana",
    ]);
    const weekend = snoozeChoices(wednesday)[3]!.at;
    expect([weekend.getDay(), weekend.getHours()]).toEqual([6, 9]);
    // Sunday night: tomorrow is Monday.
    expect(labels(new Date(2026, 11, 27, 23))).toEqual(["Domani mattina", "Tra una settimana"]);
    for (const now of [wednesday, new Date(2026, 11, 25, 16, 59), new Date(2026, 11, 26, 20)])
      for (const c of snoozeChoices(now)) expect(c.at.getTime()).toBeGreaterThan(now.getTime());
  });

  it("says when in few words", () => {
    const now = new Date(2026, 11, 23, 10, 30);
    expect(snoozeWhen(new Date(2026, 11, 23, 19).getTime(), now)).toBe("oggi 19:00");
    expect(snoozeWhen(new Date(2026, 11, 24, 8).getTime(), now)).toBe("domani 08:00");
    expect(snoozeWhen(new Date(2026, 11, 28, 8).getTime(), now)).toBe("lun 28, 08:00");
    expect(snoozeWhen(new Date(2027, 0, 12, 8).getTime(), now)).toBe("12 gen, 08:00");
  });
});
