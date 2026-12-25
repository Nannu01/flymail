import { describe, expect, it } from "vitest";

import { contrastRatio, hexToOklch, type Oklch } from "@/lib/oklch";

import { darkBackground, darken, darkText, parseRgb } from "./dark-mail";

const paper: Oklch = { l: 0.185, c: 0.005, h: 265 };
const hex = (s: string) => hexToOklch(s)!;

describe("messages in the dark theme", () => {
  it("turns white into the page and leaves dark and vivid colors", () => {
    expect(darkBackground(hex("#ffffff"), paper)!.l).toBeCloseTo(paper.l, 2);
    expect(darkBackground(hex("#e5e7eb"), paper)!.l).toBeGreaterThan(paper.l + 0.02);
    expect(darkBackground(hex("#101828"), paper)).toBeNull();
    expect(darkBackground(hex("#1a73e8"), paper)).toBeNull();
    expect(darkBackground(hex("#ffcc00"), paper)).toBeNull();
  });

  it("makes every text readable", () => {
    for (const c of ["#000000", "#333333", "#777777", "#0000ee", "#8b0000", "#1a5c2e"]) {
      const text = darkText(hex(c), paper) ?? hex(c);
      expect(contrastRatio(text, paper), c).toBeGreaterThanOrEqual(4.5);
    }
    expect(darkText(hex("#ffffff"), paper)).toBeNull();
  });

  it("follows what is behind each text", () => {
    const doc = document;
    doc.body.innerHTML = `<div id="card" style="background-color: rgb(255, 255, 255); color: rgb(17, 17, 17)">
        <p id="text">Testo</p>
        <a id="button" style="background-color: rgb(26, 115, 232); color: rgb(255, 255, 255)">Apri</a>
        <p id="sun" style="background-color: rgb(255, 204, 0)">Avviso</p>
      </div>`;
    darken(doc, paper);
    const style = (id: string) => doc.getElementById(id)!.style;
    expect(parseRgb(style("card").backgroundColor)!.color.l).toBeLessThan(0.25);
    expect(parseRgb(style("text").color)!.color.l).toBeGreaterThan(0.8);
    expect(style("button").backgroundColor).toBe("rgb(26, 115, 232)");
    expect(style("button").color).toBe("rgb(255, 255, 255)");
    // Dark text on yellow, although the page around it changed.
    expect(style("sun").color).toBe("rgb(17, 17, 17)");
  });
});
