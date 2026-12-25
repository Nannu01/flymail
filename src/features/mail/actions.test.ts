import { describe, expect, it } from "vitest";

import { nextAfter } from "./actions";

describe("what opens after a conversation leaves", () => {
  const order = [1, 2, 3, 4];
  it("the next one, or the one before at the end", () => {
    expect(nextAfter(order, new Set([2]))).toBe(3);
    expect(nextAfter(order, new Set([4]))).toBe(3);
    expect(nextAfter(order, new Set(order))).toBeNull();
  });
  it("the one before, or the next one at the top", () => {
    expect(nextAfter(order, new Set([3]), "previous")).toBe(2);
    expect(nextAfter(order, new Set([1]), "previous")).toBe(2);
  });
  it("nothing, to go back to the list", () => {
    expect(nextAfter(order, new Set([2]), "list")).toBeNull();
  });
});
