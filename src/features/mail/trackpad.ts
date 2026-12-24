/**
 * Whether the fingers are on the trackpad (`crates/trackpad`): wheel events alone do not tell
 * holding still from having let go, nor a movement from its momentum.
 */
import { isTauri } from "@/lib/tauri";

/** `unknown` where the system does not say: Windows, the browser, or no gesture seen yet. */
export type Fingers = "unknown" | "down" | "up" | "cancelled";

let fingers: Fingers = "unknown";
const listeners = new Set<(f: Fingers) => void>();

export const trackpad = {
  get fingers(): Fingers {
    return fingers;
  },
  subscribe(listener: (f: Fingers) => void): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
  },
  set(next: Fingers): void {
    fingers = next;
    for (const l of [...listeners]) l(next);
  },
};

if (isTauri) {
  void import("@tauri-apps/api/event").then(({ listen }) =>
    listen<Fingers>("trackpad", ({ payload }) => trackpad.set(payload)),
  );
}
