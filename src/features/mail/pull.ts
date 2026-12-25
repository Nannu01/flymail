/** Pulling the list down past its beginning, from wheel events (docs/UI_SPEC.md §4.1). */
import type { Fingers } from "./trackpad";

/** How far the list goes, however long the pull. */
const LIMIT = 96;
/** The list resists: it follows less and less. */
const SOFTNESS = 230;
/** Past here letting go updates the list. */
export const ENOUGH = 52;
/** Without events for this long a turn of the wheel is over. */
export const WHEEL_PAUSE = 220;

export type Turn = {
  deltaX: number;
  deltaY: number;
  /** Milliseconds. */
  at: number;
  /** The list is at its beginning. */
  top: boolean;
  fingers: Fingers;
};

export class PullTracker {
  private pulled = 0;
  private last = -Infinity;
  /** This turn of a wheel began with the list already at its beginning. */
  private fromTop = false;
  /** A mouse, or a system that does not say when the fingers leave. */
  byWheel = false;

  /** How far the list is from its place. */
  get offset(): number {
    return LIMIT * (1 - Math.exp(-this.pulled / SOFTNESS));
  }

  get enough(): boolean {
    return this.offset >= ENOUGH;
  }

  turn({ deltaX, deltaY, at, top, fingers }: Turn): number {
    const begins = at - this.last > WHEEL_PAUSE;
    this.last = at;
    if (fingers === "down") this.byWheel = false;
    else if (begins) {
      this.byWheel = true;
      this.fromTop = top;
    }
    // Momentum, or a scroll that has just reached the beginning.
    if (fingers !== "down" && !(this.byWheel && this.fromTop)) return this.offset;
    if (this.pulled === 0 && (!top || deltaY >= 0 || Math.abs(deltaX) > Math.abs(deltaY))) return 0;
    this.pulled = Math.max(0, this.pulled - deltaY);
    return this.offset;
  }

  /** The end of the gesture: true if it was enough. */
  release(): boolean {
    const { enough } = this;
    this.pulled = 0;
    this.fromTop = false;
    return enough;
  }
}
