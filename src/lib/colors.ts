import type { Oklch } from "./oklch";

/**
 * Account colors (docs/UI_SPEC.md §2.2): a palette of 12 hues with the same lightness and
 * chroma. The actual L/C come from CSS variables so the dark theme can brighten them.
 */
export const ACCOUNT_PALETTE = [
  { id: "blue", name: "Blu", hue: 260 },
  { id: "indigo", name: "Indaco", hue: 280 },
  { id: "violet", name: "Viola", hue: 305 },
  { id: "fuchsia", name: "Fucsia", hue: 330 },
  { id: "pink", name: "Rosa", hue: 0 },
  { id: "red", name: "Rosso", hue: 25 },
  { id: "orange", name: "Arancio", hue: 50 },
  { id: "amber", name: "Ambra", hue: 75 },
  { id: "lime", name: "Lime", hue: 125 },
  { id: "green", name: "Verde", hue: 150 },
  { id: "teal", name: "Acqua", hue: 195 },
  { id: "slate", name: "Ardesia", hue: 240, chroma: 0.03 },
] as const;

export type PaletteId = (typeof ACCOUNT_PALETTE)[number]["id"];

/** Stored account color: `palette:<id>` or a custom `oklch(L C H)`. */
export type AccountColor = `palette:${PaletteId}` | `oklch(${string})`;

/** CSS color for an account, theme-aware for palette colors. */
export function accountColorCss(color: AccountColor): string {
  if (color.startsWith("palette:")) {
    const entry = ACCOUNT_PALETTE.find((p) => `palette:${p.id}` === color);
    if (entry) {
      const chroma = "chroma" in entry ? entry.chroma : "var(--account-c)";
      return `oklch(var(--account-l) ${chroma} ${entry.hue})`;
    }
  }
  const custom = parseCustomColor(color);
  // Like the palette, custom colors get a little lighter on the dark theme.
  if (custom) return `oklch(calc(${custom.l} + var(--account-dl)) ${custom.c} ${custom.h})`;
  return "var(--muted-foreground)";
}

/** The channels of a custom `oklch(L C H)` color, or `null` for palette colors. */
export function parseCustomColor(color: string): Oklch | null {
  const m = /^oklch\(\s*([\d.]+)\s+([\d.]+)\s+([\d.]+)\s*\)$/.exec(color);
  return m ? { l: Number(m[1]), c: Number(m[2]), h: Number(m[3]) } : null;
}

/** Limits that keep a custom color readable as a stripe or a dot on both themes. */
export const CUSTOM_L: [number, number] = [0.45, 0.75];
export const CUSTOM_C: [number, number] = [0, 0.22];

/** Stored form of a custom color, forced into the readable range. */
export function customColor({ l, c, h }: Oklch): AccountColor {
  const clamp = (v: number, [lo, hi]: [number, number]) => Math.min(hi, Math.max(lo, v));
  const hue = ((h % 360) + 360) % 360;
  return `oklch(${+clamp(l, CUSTOM_L).toFixed(3)} ${+clamp(c, CUSTOM_C).toFixed(3)} ${+hue.toFixed(1)})`;
}

/** First palette color not used yet, proposed for a new account. */
export function nextFreeColor(used: readonly AccountColor[]): AccountColor {
  const free = ACCOUNT_PALETTE.find((p) => !used.includes(`palette:${p.id}`));
  return `palette:${(free ?? ACCOUNT_PALETTE[0]).id}`;
}

/** Stable soft color for initials avatars, derived from the address. */
export function initialsHue(seed: string): number {
  let h = 0;
  for (let i = 0; i < seed.length; i++) h = (h * 31 + seed.charCodeAt(i)) >>> 0;
  return h % 360;
}
