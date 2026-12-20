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
  if (/^oklch\(\s*[\d.]+\s+[\d.]+\s+[\d.]+\s*\)$/.test(color)) return color;
  return "var(--muted-foreground)";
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
