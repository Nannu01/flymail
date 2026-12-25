import { describe, expect, it } from "vitest";

import { conflict, displayKeys, keyOf, SHORTCUT_IDS, shortcutMap, withReplyAll } from "./shortcuts";

const press = (key: string, extra: Partial<KeyboardEvent> = {}) =>
  keyOf({
    key,
    code: "",
    metaKey: false,
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    ...extra,
  });

describe("shortcuts", () => {
  it("writes keys the same way on every layout", () => {
    expect(press("e")).toBe("e");
    expect(press("U", { shiftKey: true })).toBe("shift+u");
    // Italian Mac: ⌥à. US: ⇧3. The same symbol either way.
    expect(press("#", { altKey: true })).toBe("#");
    expect(press("#", { shiftKey: true })).toBe("#");
    expect(press('"', { metaKey: true, shiftKey: true, code: "Digit2" })).toBe("mod+shift+2");
    expect(press("Enter", { ctrlKey: true })).toBe("mod+enter");
    expect(press("Shift", { shiftKey: true })).toBeNull();
  });

  it("has no two actions on the same keys in the same place", () => {
    for (const id of SHORTCUT_IDS) {
      for (const k of shortcutMap([]).keys()) {
        if (shortcutMap([]).get(k)!.includes(id)) expect(conflict(id, k, [])).toBeNull();
      }
    }
  });

  it("follows the user's changes", () => {
    const custom = [{ action: "archive", keys: "y" }];
    expect(shortcutMap(custom).get("y")).toEqual(["archive"]);
    expect(shortcutMap(custom).get("e")).not.toContain("archive");
    expect(conflict("trash", "y", custom)).toBe("archive");
  });

  it("shows keys as the platform writes them", () => {
    expect(displayKeys("mod+shift+f", true)).toBe("⌘⇧F");
    expect(displayKeys("mod+shift+f", false)).toBe("Ctrl+Maiusc+F");
    expect(displayKeys("g i", true)).toBe("G poi I");
  });

  it("swaps the two answers for who usually answers everybody", () => {
    expect(withReplyAll([], false)).toEqual([]);
    expect(shortcutMap(withReplyAll([], true)).get("r")).toContain("replyAll");
    const mine = [{ action: "reply", keys: "x" }];
    const map = shortcutMap(withReplyAll(mine, true));
    expect(map.get("x")).toContain("replyAll");
    expect(map.get("a")).toContain("reply");
  });
});
