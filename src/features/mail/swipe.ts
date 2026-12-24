/**
 * The swipe gesture, apart from the DOM (docs/UI_SPEC.md §4.3): when a movement is a swipe
 * rather than a scroll, how far it goes, and which of the four actions it reaches.
 */
export type SwipeStage = "none" | "short" | "long";
export type SwipeState = { offset: number; stage: SwipeStage };

/** Movement before deciding between scroll and swipe. */
const DECIDE = 10;
/** A swipe must be clearly more horizontal than vertical. */
const RATIO = 1.6;
/** Going back this far from the farthest point is a change of mind: nothing will run. */
const RETREAT = 16;
/** After a change of mind the action needs a new, deliberate movement this long. */
const REARM = 40;

/** Distances in px for a row of this width; `distance` is the user's sensitivity. */
export function thresholds(width: number, distance: number): { short: number; long: number } {
  const short = Math.max(72, width * 0.2) * distance;
  return { short, long: Math.min(Math.max(width * 0.55 * distance, short + 60), width * 0.92) };
}

export class SwipeTracker {
  private x = 0;
  private y = 0;
  private decided: "swipe" | "scroll" | null = null;
  private lastDelta = 0;
  private peak = 0;
  private slowing = 0;
  private stage: SwipeStage = "none";
  private side = 0;
  private farthest = 0;
  /** Set after a change of mind: the nearest point to the start since then. */
  private nearest: number | null = null;
  private readonly limits: { short: number; long: number };

  constructor(width: number, distance: number) {
    this.limits = thresholds(width, distance);
  }

  get isSwipe(): boolean {
    return this.decided === "swipe";
  }

  get isScroll(): boolean {
    return this.decided === "scroll";
  }

  /**
   * Adds a movement: finger, mouse, or wheel with `momentum` (after the fingers leave the
   * trackpad the system goes on sending smaller and smaller steps, which must not carry a
   * short swipe into the long action).
   */
  move(dx: number, dy: number, momentum = false): SwipeState {
    this.x += dx;
    this.y += dy;
    if (this.decided === null) {
      const [ax, ay] = [Math.abs(this.x), Math.abs(this.y)];
      if (Math.max(ax, ay) < DECIDE) return { offset: 0, stage: "none" };
      this.decided = ax > ay * RATIO ? "swipe" : "scroll";
    }
    if (this.decided === "scroll") return { offset: 0, stage: "none" };
    const size = Math.abs(dx);
    this.slowing =
      size < Math.abs(this.lastDelta)
        ? this.slowing + 1
        : size > Math.abs(this.lastDelta)
          ? 0
          : this.slowing;
    this.lastDelta = dx;
    this.peak = Math.max(this.peak, size);
    const reached = Math.abs(this.x);
    const stage = this.reach(reached);
    const coasting = momentum && this.slowing >= 3;
    if (!(coasting && stage === "long" && this.stage !== "long")) this.stage = stage;
    return { offset: this.x, stage: this.stage };
  }

  /** The action within reach, unless the movement is going back towards the start. */
  private reach(reached: number): SwipeStage {
    const side = Math.sign(this.x);
    if (side !== this.side) {
      this.side = side;
      this.farthest = 0;
      this.nearest = null;
    }
    if (this.nearest === null) {
      if (this.farthest - reached >= RETREAT) this.nearest = reached;
      else this.farthest = Math.max(this.farthest, reached);
    } else {
      this.nearest = Math.min(this.nearest, reached);
      if (reached - this.nearest >= Math.max(REARM, this.limits.short / 2)) {
        this.nearest = null;
        this.farthest = reached;
      }
    }
    if (this.nearest !== null) return "none";
    return reached >= this.limits.long ? "long" : reached >= this.limits.short ? "short" : "none";
  }

  /** Only momentum seems to be arriving (a guess, where the system does not tell). */
  get coasted(): boolean {
    return this.slowing >= 6 && Math.abs(this.lastDelta) < this.peak * 0.35;
  }
}
