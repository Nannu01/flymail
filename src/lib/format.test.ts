import { listDate } from "./format";

describe("listDate", () => {
  const now = new Date(2026, 11, 20, 15, 0); // Sunday 20 Dec 2026

  it("shows the time for today", () => {
    expect(listDate(new Date(2026, 11, 20, 9, 5).getTime(), now)).toBe("09:05");
  });
  it("says ieri for yesterday", () => {
    expect(listDate(new Date(2026, 11, 19, 23, 0).getTime(), now)).toBe("ieri");
  });
  it("shows the weekday within a week", () => {
    expect(listDate(new Date(2026, 11, 16, 12, 0).getTime(), now)).toBe("mer");
  });
  it("shows day and month in the same year", () => {
    expect(listDate(new Date(2026, 2, 3).getTime(), now)).toBe("3 mar");
  });
  it("shows the full date for older years", () => {
    expect(listDate(new Date(2024, 0, 9).getTime(), now)).toBe("09/01/24");
  });
});
