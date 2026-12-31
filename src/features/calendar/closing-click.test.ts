import { renderHook } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";

import { useClosingClick } from "./closing-click";
import { useCalendar } from "./store";

afterEach(() => vi.restoreAllMocks());

it("a double click right after closing an event does not create another", () => {
  const now = vi.spyOn(performance, "now").mockReturnValue(1000);
  const { result } = renderHook(() => useClosingClick());

  result.current.note();
  expect(result.current.just()).toBe(false);

  useCalendar.setState({ open: {} as never });
  result.current.note();
  useCalendar.setState({ open: null });
  now.mockReturnValue(1300);
  expect(result.current.just()).toBe(true);
  now.mockReturnValue(1700);
  expect(result.current.just()).toBe(false);
});
