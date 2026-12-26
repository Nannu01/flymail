/** What the clock, the camera and the gesture bar cover of the page of a phone. */
import { isPhone } from "@/lib/platform";

const SIDES = ["top", "right", "bottom", "left"] as const;
const GAP = 8;
let covered: readonly number[] = [];

/** From the system: top, right, bottom and left, in CSS pixels. */
export function setInsets(insets: readonly number[]) {
  covered = insets;
  for (const [i, side] of SIDES.entries())
    document.documentElement.style.setProperty(`--inset-${side}`, `${insets[i] ?? 0}px`);
}

/** How far from the edges menus and lists stay: they float over the whole page, so also under
 * the bars. On a computer the usual distance of each one. */
export function clearOfBars(): Record<(typeof SIDES)[number], number> | undefined {
  if (!isPhone) return undefined;
  const at = (i: number) => (covered[i] ?? 0) + GAP;
  return { top: at(0), right: at(1), bottom: at(2), left: at(3) };
}
