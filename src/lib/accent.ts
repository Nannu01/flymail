import { ACCOUNT_PALETTE, type PaletteId } from "@/lib/colors";
import { contrastRatio, type Oklch } from "@/lib/oklch";
import { DEFAULT_ACCENT } from "@/lib/settings-model";

/** `--primary-foreground` of the light theme (globals.css); the contrast test checks they match. */
export const LIGHT_PRIMARY_FOREGROUND: Oklch = { l: 0.99, c: 0.002, h: 265 };

/**
 * Accent for a hue: the default lightness, lowered just enough for white button text to stay
 * WCAG AA (greens and teals are bright at the same OKLCH lightness).
 */
export function accessibleAccent(h: number, c: number = DEFAULT_ACCENT.c): Oklch {
  let l = DEFAULT_ACCENT.l;
  while (l > 0.3 && contrastRatio(LIGHT_PRIMARY_FOREGROUND, { l, c, h }) < 4.5) {
    l = Math.round((l - 0.01) * 100) / 100;
  }
  return { l, c, h };
}

/** Hues of the accents: unlike the account colors they share lightness and chroma. */
const HUES: Record<PaletteId, number> = {
  blue: 260,
  indigo: 280,
  violet: 305,
  fuchsia: 330,
  pink: 0,
  red: 25,
  orange: 50,
  amber: 75,
  lime: 125,
  green: 150,
  teal: 195,
  slate: 240,
};

/** Accent swatches offered in Settings → Appearance. */
export const ACCENT_CHOICES = ACCOUNT_PALETTE.map((p) => ({
  id: p.id,
  name: p.name,
  color: accessibleAccent(HUES[p.id], p.id === "slate" ? 0.06 : DEFAULT_ACCENT.c),
}));
