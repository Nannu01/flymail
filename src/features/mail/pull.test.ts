import { describe, expect, it } from "vitest";

import { PullTracker, type Turn } from "./pull";

const turns = (t: PullTracker, n: number, deltaY: number, more: Partial<Turn> = {}, from = 0) => {
  for (let i = 0; i < n; i++)
    t.turn({ deltaX: 0, deltaY, at: from + i * 16, top: true, fingers: "down", ...more });
};

describe("pulling the list", () => {
  it("updates only when it went far enough and was not pushed back", () => {
    const t = new PullTracker();
    turns(t, 10, -10);
    expect(t.offset).toBeGreaterThan(0);
    expect(t.release()).toBe(false);
    expect(t.offset).toBe(0);
    turns(t, 25, -10, {}, 1000);
    expect(t.enough).toBe(true);
    turns(t, 20, 10, {}, 1400);
    expect(t.release()).toBe(false);
  });

  it("ignores momentum and scrolls that only reach the beginning", () => {
    const t = new PullTracker();
    turns(t, 5, -40, { top: false });
    turns(t, 30, -40, { fingers: "up" }, 80);
    expect(t.offset).toBe(0);
    // A wheel that goes on turning after the list has ended.
    turns(t, 3, -100, { top: false, fingers: "unknown" }, 5000);
    turns(t, 5, -100, { fingers: "unknown" }, 5048);
    expect(t.offset).toBe(0);
  });

  it("works with a mouse, also after a trackpad was used", () => {
    const t = new PullTracker();
    turns(t, 3, -100, { fingers: "up" }, 9000);
    expect(t.byWheel).toBe(true);
    expect(t.release()).toBe(true);
  });
});
