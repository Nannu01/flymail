import type { Oklch } from "./oklch";

/**
 * Account colors (docs/UI_SPEC.md §2.2): 12 strong colors that differ in lightness as well as
 * in hue. The values are the `--account-<id>` variables of globals.css, one set per theme;
 * `darkInk` marks the light ones, which need dark text on top.
 */
export const ACCOUNT_PALETTE = [
  { id: "blue", name: "Blu" },
  { id: "indigo", name: "Indaco" },
  { id: "violet", name: "Viola" },
  { id: "fuchsia", name: "Fucsia" },
  { id: "pink", name: "Rosa", darkInk: true },
  { id: "red", name: "Rosso" },
  { id: "orange", name: "Arancio", darkInk: true },
  { id: "amber", name: "Giallo", darkInk: true },
  { id: "lime", name: "Lime", darkInk: true },
  { id: "green", name: "Verde" },
  { id: "teal", name: "Acqua", darkInk: true },
  { id: "slate", name: "Ardesia" },
] as const;

/** The order they are proposed in for new accounts: the most different first. */
const PROPOSED: readonly PaletteId[] = [
  "blue",
  "red",
  "green",
  "amber",
  "fuchsia",
  "teal",
  "orange",
  "violet",
  "lime",
  "pink",
  "slate",
  "indigo",
];

export type PaletteId = (typeof ACCOUNT_PALETTE)[number]["id"];

/** Stored account color: `palette:<id>` or a custom `oklch(L C H)`. */
export type AccountColor = `palette:${PaletteId}` | `oklch(${string})`;

/** CSS color for an account, theme-aware for palette colors. */
export function accountColorCss(color: AccountColor): string {
  if (color.startsWith("palette:")) {
    const entry = ACCOUNT_PALETTE.find((p) => `palette:${p.id}` === color);
    if (entry) return `var(--account-${entry.id})`;
  }
  const custom = parseCustomColor(color);
  // Like the palette, custom colors get a little lighter on the dark theme.
  if (custom) return `oklch(calc(${custom.l} + var(--account-dl)) ${custom.c} ${custom.h})`;
  return "var(--muted-foreground)";
}

/** A readable text color on top of an account color. */
export function accountInkCss(color: AccountColor): string {
  const entry = ACCOUNT_PALETTE.find((p) => `palette:${p.id}` === color);
  const light = entry ? "darkInk" in entry : (parseCustomColor(color)?.l ?? 0) > 0.66;
  return light ? "var(--account-ink-dark)" : "var(--account-ink)";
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
  const free = PROPOSED.find((id) => !used.includes(`palette:${id}`));
  return `palette:${free ?? PROPOSED[0]!}`;
}

/** Stable soft color for initials avatars, derived from the address. */
export function initialsHue(seed: string): number {
  let h = 0;
  for (let i = 0; i < seed.length; i++) h = (h * 31 + seed.charCodeAt(i)) >>> 0;
  return h % 360;
}
