import { describe, expect, it } from "vitest";

import { daysUntilExpiry, parseTokenExpiry, updateErrorText } from "@/lib/updates";

describe("token expiry", () => {
  it("parses GitHub's header format", () => {
    expect(parseTokenExpiry("2027-06-01 12:00:00 UTC")?.toISOString()).toBe(
      "2027-06-01T12:00:00.000Z",
    );
    expect(parseTokenExpiry("2026-12-21T10:00:00Z")?.toISOString()).toBe(
      "2026-12-21T10:00:00.000Z",
    );
    expect(parseTokenExpiry("never")).toBeNull();
    expect(parseTokenExpiry(null)).toBeNull();
  });

  it("counts whole days left", () => {
    const now = new Date("2027-05-18T12:00:00Z");
    expect(daysUntilExpiry("2027-06-01 12:00:00 UTC", now)).toBe(14);
    expect(daysUntilExpiry("2027-06-01 11:59:00 UTC", now)).toBe(13);
    expect(daysUntilExpiry("2027-05-17 12:00:00 UTC", now)).toBe(-1);
    expect(daysUntilExpiry(undefined, now)).toBeNull();
  });
});

describe("updateErrorText", () => {
  it("explains token problems without echoing backend messages", () => {
    const text = updateErrorText({ kind: "updateBadToken", message: "internal detail" });
    expect(text).toContain("token");
    expect(text).not.toContain("internal detail");
  });

  it("handles non-command errors", () => {
    expect(updateErrorText(new Error("boom"))).toMatch(/imprevisto/);
  });
});
