import { describe, expect, it } from "vitest";

import { customColor, parseCustomColor } from "./colors";
import { hexToOklch, oklchToHex } from "./oklch";

describe("hex and OKLCH", () => {
  it("round-trips sRGB colors", () => {
    for (const hex of ["#000000", "#ffffff", "#3b82f6", "#d97706", "#808080", "#00ff00"])
      expect(oklchToHex(hexToOklch(hex)!)).toBe(hex);
    expect(hexToOklch("fff")).toEqual(hexToOklch("#ffffff"));
  });

  it("matches the CSS reference values for red", () => {
    const red = hexToOklch("#ff0000")!;
    expect(red.l).toBeCloseTo(0.628, 3);
    expect(red.c).toBeCloseTo(0.2577, 3);
    expect(red.h).toBeCloseTo(29.23, 1);
  });

  it("refuses anything else", () => {
    for (const bad of ["", "#12", "#12345", "rosso", "#gggggg"]) expect(hexToOklch(bad)).toBeNull();
  });
});

describe("customColor", () => {
  it("keeps colors readable and in the stored form", () => {
    expect(customColor({ l: 0.6, c: 0.15, h: 200 })).toBe("oklch(0.6 0.15 200)");
    // Black, white and neon are pulled into the readable range.
    expect(parseCustomColor(customColor(hexToOklch("#000000")!))?.l).toBe(0.45);
    expect(parseCustomColor(customColor(hexToOklch("#ffffff")!))?.l).toBe(0.75);
    expect(parseCustomColor(customColor(hexToOklch("#00ff00")!))?.c).toBe(0.22);
  });
});
