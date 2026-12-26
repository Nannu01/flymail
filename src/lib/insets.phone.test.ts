import { expect, it, vi } from "vitest";

import { clearOfBars, setInsets } from "./insets";

vi.hoisted(() => {
  Object.defineProperty(navigator, "userAgent", { value: "Mozilla/5.0 (Linux; Android 16)" });
});

it("keeps menus away from the clock and the gesture bar", () => {
  setInsets([48, 0, 24, 0]);
  expect(clearOfBars()).toEqual({ top: 56, right: 8, bottom: 32, left: 8 });
  expect(document.documentElement.style.getPropertyValue("--inset-top")).toBe("48px");
});
