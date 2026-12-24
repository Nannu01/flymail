import { describe, expect, it } from "vitest";

import { SwipeTracker, thresholds } from "./swipe";

describe("swipe", () => {
  it("reaches the short and the long action at their distances", () => {
    expect(thresholds(380, 1).short).toBeCloseTo(76);
    expect(thresholds(380, 1).long).toBeCloseTo(209);
    const t = new SwipeTracker(380, 1);
    expect(t.move(20, 1).stage).toBe("none");
    expect(t.move(60, 0).stage).toBe("short");
    expect(t.move(140, 0).stage).toBe("long");
    // Going back changes one's mind.
    expect(t.move(-120, 0).stage).toBe("short");
    expect(t.move(-60, 0).stage).toBe("none");
  });

  it("never starts from a vertical scroll, even when it drifts sideways later", () => {
    const t = new SwipeTracker(380, 1);
    t.move(3, 9);
    t.move(4, 12);
    expect(t.isScroll).toBe(true);
    for (let i = 0; i < 30; i++) expect(t.move(30, 0)).toEqual({ offset: 0, stage: "none" });
    // A diagonal movement is a scroll too.
    const d = new SwipeTracker(380, 1);
    d.move(10, 8);
    expect(d.isSwipe).toBe(false);
  });

  it("momentum does not turn a short swipe into the long action", () => {
    const t = new SwipeTracker(380, 1);
    for (const dx of [-10, -25, -40, -40]) t.move(dx, 0, true);
    let state = t.move(-38, 0, true);
    expect(state.stage).toBe("short");
    for (const dx of [-35, -32, -30, -27, -24, -20, -15, -12]) state = t.move(dx, 0, true);
    expect(state.offset).toBeLessThan(-209);
    expect(state.stage).toBe("short");
    expect(t.coasted).toBe(true);
  });

  it("a firmer setting needs a longer movement", () => {
    expect(thresholds(400, 1.6).short).toBeCloseTo(128);
    expect(thresholds(400, 1.6).long).toBeLessThan(400);
    expect(thresholds(400, 0.6).short).toBeLessThan(thresholds(400, 1).short);
  });
});
