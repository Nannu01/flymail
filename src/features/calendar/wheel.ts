/**
 * Turns the wheel into steps, one per push: a notch of a mouse, or a swipe on a trackpad with
 * all the inertia that follows it.
 */
const PUSH = 40;
/** Without events for this long the push is over. */
const PAUSE = 180;
/** Between two steps of a wheel that keeps turning. */
const REPEAT = 350;

export function wheelSteps(): (delta: number, at: number) => -1 | 0 | 1 {
  let sum = 0;
  let last = -Infinity;
  let lastSize = 0;
  let steppedAt = -Infinity;
  let coasting = false;
  return (delta, at) => {
    const size = Math.abs(delta);
    // Inertia only slows down: an event as strong as the one before is the user's hand.
    const pushed = size >= PUSH && size >= lastSize && at - steppedAt >= REPEAT;
    if (at - last > PAUSE || pushed) {
      coasting = false;
      sum = 0;
    }
    last = at;
    lastSize = size;
    if (coasting) return 0;
    sum += delta;
    if (Math.abs(sum) < PUSH) return 0;
    const step = sum > 0 ? 1 : -1;
    coasting = true;
    steppedAt = at;
    sum = 0;
    return step;
  };
}
