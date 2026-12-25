/**
 * Messages written for white paper, shown in the dark theme: light backgrounds become dark and
 * dark text becomes light, while pictures, buttons and what is already dark stay as they are
 * (docs/UI_SPEC.md §5.2). It works on the colors as computed, wherever they were set.
 */
import { contrastRatio, hexToOklch, oklchToHex, type Oklch } from "@/lib/oklch";

/** What is behind a text: the color, and whether it is still the one its author chose. */
type Behind = { color: Oklch; changed: boolean };

/** Beyond this the colors are the message: left alone. */
const TOO_MANY = 15_000;
const VIVID = 0.1;

export function darkBackground(c: Oklch, paper: Oklch): Oklch | null {
  if (c.l < 0.5 || c.c > VIVID) return null;
  // White becomes the page itself; the darker shades of grey stand out from it.
  return { l: paper.l + (1 - c.l) * 0.6, c: Math.min(c.c * 0.8, 0.05), h: c.h };
}

export function darkText(c: Oklch, behind: Oklch): Oklch | null {
  if (c.l >= 0.8 || contrastRatio(c, behind) >= 4.5) return null;
  const out = { l: Math.max(c.l, 0.95 - 0.36 * c.l), c: Math.min(c.c * 0.85, 0.15), h: c.h };
  while (out.l < 0.96 && contrastRatio(out, behind) < 4.5) out.l += 0.03;
  return out;
}

function darkBorder(c: Oklch, paper: Oklch): Oklch | null {
  if (c.c > VIVID) return null;
  // As far from the page as it was from white.
  return { l: Math.min(0.62, paper.l + 0.06 + (1 - c.l) * 0.5), c: Math.min(c.c, 0.05), h: c.h };
}

const RGB = /rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:\s*[,/]\s*([\d.]+)(%?))?\s*\)/;

/** `rgb(…)` as browsers compute it, with its opacity. */
export function parseRgb(css: string): { color: Oklch; alpha: number } | null {
  const m = RGB.exec(css);
  if (!m) return null;
  const hex = [m[1], m[2], m[3]]
    .map((v) =>
      Math.min(255, Math.round(Number(v)))
        .toString(16)
        .padStart(2, "0"),
    )
    .join("");
  const alpha = m[4] === undefined ? 1 : Number(m[4]) / (m[5] ? 100 : 1);
  const color = hexToOklch(hex);
  return color && { color, alpha };
}

function css(color: Oklch, alpha = 1): string {
  const hex = oklchToHex(color);
  if (alpha >= 1) return hex;
  return `${hex}${Math.round(alpha * 255)
    .toString(16)
    .padStart(2, "0")}`;
}

const SIDES = ["top", "right", "bottom", "left"] as const;

type Change = [HTMLElement, string, string];

/** The new background of an element, and what its texts are written on. */
function background(
  el: HTMLElement,
  style: CSSStyleDeclaration,
  under: Behind,
  paper: Oklch,
  changes: Change[],
): Behind {
  let behind = under;
  const own = parseRgb(style.backgroundColor);
  const image = style.backgroundImage;
  const picture = image?.includes("url(");
  if (own && own.alpha > 0.02) {
    const dark = picture ? null : darkBackground(own.color, paper);
    if (dark) changes.push([el, "background-color", css(dark, own.alpha)]);
    if (own.alpha >= 0.5) behind = { color: dark ?? own.color, changed: dark !== null };
  }
  if (picture) return { ...behind, changed: false };
  if (image?.includes("gradient(")) {
    let first: Behind | null = null;
    const next = image.replace(new RegExp(RGB, "g"), (token) => {
      const c = parseRgb(token);
      const dark = c && darkBackground(c.color, paper);
      if (c && c.alpha >= 0.5) first ??= { color: dark ?? c.color, changed: dark !== null };
      return dark ? css(dark, c!.alpha) : token;
    });
    if (next !== image) changes.push([el, "background-image", next]);
    if (first) behind = first;
  }
  return behind;
}

/** Turns a whole document dark. `paper` is the color behind it. */
export function darken(doc: Document, paper: Oklch): void {
  const all = doc.body.querySelectorAll<HTMLElement>("*");
  if (all.length > TOO_MANY) return;
  const view = doc.defaultView ?? window;
  const seen = new Map<Element, Behind>();
  const page: Behind = { color: paper, changed: true };
  // Read everything first: writing in between would compute the styles again each time.
  const changes: Change[] = [];
  for (const el of [doc.body, ...all]) {
    const style = view.getComputedStyle(el);
    const under = (el.parentElement && seen.get(el.parentElement)) ?? page;
    const behind = background(el, style, under, paper, changes);
    seen.set(el, behind);
    if (!behind.changed) {
      // Under a dark page the color may have been inherited: here it stays as it was.
      if (under.changed) changes.push([el, "color", style.color]);
      continue;
    }
    const text = parseRgb(style.color);
    const light = text && darkText(text.color, behind.color);
    if (light) changes.push([el, "color", css(light, Math.max(text.alpha, 0.7))]);
    else if (style.color) changes.push([el, "color", style.color]);
    for (const side of SIDES) {
      const width = style.getPropertyValue(`border-${side}-width`);
      const line = style.getPropertyValue(`border-${side}-style`);
      if (!parseFloat(width) || line === "none" || line === "") continue;
      const border = parseRgb(style.getPropertyValue(`border-${side}-color`));
      const dark = border && border.alpha > 0 && darkBorder(border.color, paper);
      if (dark) changes.push([el, `border-${side}-color`, css(dark, border.alpha)]);
    }
  }
  for (const [el, property, value] of changes) el.style.setProperty(property, value, "important");
}
