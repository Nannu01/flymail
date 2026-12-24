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
  });

  it("going back disarms the action until a new deliberate movement", () => {
    const t = new SwipeTracker(380, 1);
    t.move(20, 1);
    expect(t.move(240, 0).stage).toBe("long");
    // A tremble is not a change of mind.
    expect(t.move(-8, 0).stage).toBe("long");
    // Still far beyond both distances, but on the way back.
    expect(t.move(-20, 0).stage).toBe("none");
    expect(t.move(-60, 0).stage).toBe("none");
    // A light movement forward does not confirm.
    expect(t.move(15, 0).stage).toBe("none");
    expect(t.move(15, 0).stage).toBe("none");
    // A deliberate one does.
    expect(t.move(20, 0).stage).toBe("long");
  });

  it("starting again from the beginning takes the whole distance", () => {
    const t = new SwipeTracker(380, 1);
    t.move(90, 0);
    expect(t.move(-85, 0).stage).toBe("none");
    expect(t.move(60, 0).stage).toBe("none");
    expect(t.move(15, 0).stage).toBe("short");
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
