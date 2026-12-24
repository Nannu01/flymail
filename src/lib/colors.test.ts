import css from "@/styles/globals.css?raw";

import { ACCOUNT_PALETTE, accountColorCss, nextFreeColor } from "./colors";
import { contrastRatio, hexToOklch, oklchToHex, type Oklch } from "./oklch";

/** The palette as globals.css defines it, as an sRGB screen shows it. */
function shades(selector: string): { id: string; color: Oklch }[] {
  const start = css.indexOf(`${selector} {`);
  const block = css.slice(start, css.indexOf("\n}", start));
  return ACCOUNT_PALETTE.map(({ id }) => {
    const m = new RegExp(`--account-${id}: oklch\\(([\\d.]+) ([\\d.]+) ([\\d.]+)\\)`).exec(block)!;
    const [l, c, h] = m.slice(1).map(Number) as [number, number, number];
    return { id, color: hexToOklch(oklchToHex({ l, c, h }))! };
  });
}

/** Perceived difference (Euclidean distance in OKLab). */
function distance(a: Oklch, b: Oklch): number {
  const at = ({ c, h }: Oklch) => [
    c * Math.cos((h * Math.PI) / 180),
    c * Math.sin((h * Math.PI) / 180),
  ];
  const [[ax, ay], [bx, by]] = [at(a), at(b)] as [[number, number], [number, number]];
  return Math.hypot(a.l - b.l, ax - bx, ay - by);
}

describe("account colors", () => {
  it("has 12 distinct palette entries", () => {
    expect(new Set(ACCOUNT_PALETTE.map((p) => p.id)).size).toBe(12);
  });
  it("proposes the first unused color", () => {
    expect(nextFreeColor([])).toBe("palette:blue");
    expect(nextFreeColor(["palette:blue", "palette:red"])).toBe("palette:green");
  });
  it.each([
    [":root", { l: 0.995, c: 0.001, h: 265 }],
    [".dark", { l: 0.185, c: 0.005, h: 265 }],
  ])("no two colors can be mistaken for each other in %s", (selector, island) => {
    const all = shades(selector);
    for (const [i, a] of all.entries()) {
      expect(contrastRatio(a.color, island), a.id).toBeGreaterThan(1.9);
      for (const b of all.slice(i + 1))
        expect(distance(a.color, b.color), `${a.id} / ${b.id}`).toBeGreaterThan(0.12);
    }
  });
  it("accepts well-formed custom colors only", () => {
    expect(accountColorCss("oklch(0.6 0.1 40)")).toBe(
      "oklch(calc(0.6 + var(--account-dl)) 0.1 40)",
    );
    expect(accountColorCss("oklch(0.6 0.1 40); background: url(x)" as "oklch(x)")).toBe(
      "var(--muted-foreground)",
    );
  });
});
