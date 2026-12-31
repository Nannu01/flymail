/**
 * WCAG AA contrast of the design tokens (docs/UI_SPEC.md §2): reads globals.css itself, so a
 * token change that hurts legibility fails CI. Text pairs need 4.5:1.
 */
import { ACCENT_CHOICES, LIGHT_PRIMARY_FOREGROUND } from "@/lib/accent";
import { contrastRatio, mixOklch, type Oklch } from "@/lib/oklch";
import { DEFAULT_ACCENT } from "@/lib/settings-model";

import css from "./globals.css?raw";

function block(selector: string): string {
  const start = css.indexOf(`${selector} {`);
  return css.slice(start, css.indexOf("\n}", start));
}

function token(scope: string, name: string): Oklch {
  const m = new RegExp(`--${name}:\\s*oklch\\(([\\d.]+) ([\\d.]+) ([\\d.]+)\\)`).exec(block(scope));
  if (!m) throw new Error(`token --${name} not found as a literal in ${scope}`);
  return { l: Number(m[1]), c: Number(m[2]), h: Number(m[3]) };
}

/** `--primary` as globals.css derives it from the accent, per theme. */
function primary(theme: "light" | "dark", accent: Oklch): Oklch {
  return theme === "light" ? accent : { l: accent.l + 0.15, c: accent.c * 0.8, h: accent.h };
}

const themes = [
  { theme: "light" as const, scope: ":root" },
  { theme: "dark" as const, scope: ".dark" },
];

// Every swatch the accent picker offers, plus the default accent.
const accents: Oklch[] = [DEFAULT_ACCENT, ...ACCENT_CHOICES.map((choice) => choice.color)];

it("accent.ts uses the light theme's real --primary-foreground", () => {
  expect(token(":root", "primary-foreground")).toEqual(LIGHT_PRIMARY_FOREGROUND);
});

it("lightened accents stay close to the default lightness", () => {
  for (const { color } of ACCENT_CHOICES) expect(color.l).toBeGreaterThanOrEqual(0.45);
});

describe.each(themes)("$theme theme", ({ theme, scope }) => {
  const t = (name: string) => (scope === ".dark" ? token(".dark", name) : token(":root", name));
  const island = t("island");
  const surfaces = { island, canvas: t("canvas"), hover: t("hover"), raised: t("island-raised") };

  it.each(Object.entries(surfaces))("body text is AA on %s", (_name, bg) => {
    expect(contrastRatio(t("foreground"), bg)).toBeGreaterThanOrEqual(4.5);
  });

  it.each(Object.entries(surfaces))("secondary text is AA on %s", (_name, bg) => {
    expect(contrastRatio(t("muted-foreground"), bg)).toBeGreaterThanOrEqual(4.5);
  });

  it.each(["people", "communications", "notifications", "newsletters", "drafts", "spam"])(
    "the icons of %s stand out",
    (name) => {
      for (const bg of [island, t("hover")])
        expect(contrastRatio(t(name), bg)).toBeGreaterThanOrEqual(3);
    },
  );

  it("error text is AA on islands", () => {
    expect(contrastRatio(t("destructive"), island)).toBeGreaterThanOrEqual(4.5);
  });

  it.each(accents.map((a) => [a.h, a] as const))(
    "text on the primary button is AA with accent hue %s",
    (_h, accent) => {
      expect(contrastRatio(t("primary-foreground"), primary(theme, accent))).toBeGreaterThanOrEqual(
        4.5,
      );
    },
  );

  it("text is AA on the selected row", () => {
    const share = theme === "light" ? 0.12 : 0.22;
    const selection = mixOklch(primary(theme, DEFAULT_ACCENT), island, share);
    expect(contrastRatio(t("foreground"), selection)).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(t("muted-foreground"), selection)).toBeGreaterThanOrEqual(4.5);
  });
});

describe("oklch conversion", () => {
  it("maps white and black to the extremes", () => {
    expect(contrastRatio({ l: 1, c: 0, h: 0 }, { l: 0, c: 0, h: 0 })).toBeCloseTo(21, 0);
  });
});
