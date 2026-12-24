import { describe, expect, it } from "vitest";

import { mockMail } from "./mock-backend";
import { removeToken } from "./search-text";

describe("removeToken", () => {
  it("removes whole tokens only", () => {
    expect(removeToken("da:anna fattura", "da:anna")).toBe("fattura");
    expect(removeToken("da:anna da:a x", "da:a")).toBe("da:anna x");
    expect(removeToken("ciao “due parole” is:unread", '"due parole"')).toBe("ciao is:unread");
    expect(removeToken("ciao", "mondo")).toBe("ciao");
  });
});

describe("mock search", () => {
  it("combines words and operators and pages by cursor", async () => {
    const first = await mockMail.searchMail("is:unread ha:allegato", null, 20);
    expect(first.filters.map((f) => f.operator)).toEqual(["is", "ha"]);
    expect(first.threads).toHaveLength(20);
    expect(first.threads.every((t) => t.unreadCount > 0 && t.attachmentCount > 0)).toBe(true);
    const second = await mockMail.searchMail("is:unread ha:allegato", first.next, 20);
    const ids = new Set(first.threads.map((t) => t.id));
    expect(second.threads.some((t) => ids.has(t.id))).toBe(false);
  });

  it("reports values it does not understand", async () => {
    const r = await mockMail.searchMail("is:boh", null, 20);
    expect(r.ignored).toEqual(["is:boh"]);
    expect(r.threads).toEqual([]);
  });
});
