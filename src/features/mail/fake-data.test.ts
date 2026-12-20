import { DEFAULT_SETTINGS } from "@/lib/settings-model";

import { generateThreads, threadsInFolder } from "./fake-data";
import { rowHeight } from "./row-height";

describe("fake mailbox", () => {
  it("is deterministic and newest first", () => {
    const a = generateThreads(500, 7, 1_000_000_000_000);
    const b = generateThreads(500, 7, 1_000_000_000_000);
    expect(a).toEqual(b);
    for (let i = 1; i < a.length; i++) {
      expect(a[i]!.lastMessageAt).toBeLessThan(a[i - 1]!.lastMessageAt);
    }
  });

  it("generates 50,000 threads quickly", () => {
    const start = performance.now();
    expect(generateThreads(50_000)).toHaveLength(50_000);
    expect(performance.now() - start).toBeLessThan(1500);
  });

  it("filters by account and role", () => {
    const threads = generateThreads(2_000);
    const polito = threadsInFolder(threads, "polito:inbox");
    expect(polito.length).toBeGreaterThan(0);
    expect(polito.every((t) => t.accountId === "polito" && t.folderRole === "inbox")).toBe(true);
    expect(threadsInFolder(threads, "all:starred").every((t) => t.starred)).toBe(true);
  });
});

describe("rowHeight", () => {
  const [thread] = generateThreads(1);
  const a = DEFAULT_SETTINGS.appearance;

  it("is fixed in compact density", () => {
    expect(rowHeight(thread!, { ...a, density: "compact" })).toBe(40);
  });
  it("grows with preview lines and attachment chips", () => {
    const t = { ...thread!, attachments: [{ name: "a.pdf", kind: "pdf" as const, size: 1 }] };
    const base = rowHeight({ ...t, attachments: [] }, a);
    expect(rowHeight(t, a)).toBe(base + 30);
    expect(rowHeight(t, { ...a, previewLines: 2 })).toBe(rowHeight(t, a) + 20);
    expect(rowHeight(t, { ...a, showAttachmentChips: false })).toBe(base);
  });
});
