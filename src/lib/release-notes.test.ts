import { beforeEach, describe, expect, it } from "vitest";

import { version } from "../../package.json";
import {
  GROUPS,
  justUpdated,
  parseChangelog,
  parseGroups,
  PLATFORMS,
  RELEASES,
} from "./release-notes";

describe("CHANGELOG.md", () => {
  it("begins with the version being built", () => {
    expect(RELEASES[0]?.version).toBe(version);
  });

  it("is written the same way for each version", () => {
    for (const r of RELEASES) {
      expect(r.version).toMatch(/^\d+\.\d+\.\d+$/);
      expect(r.date, r.version).toMatch(/^\d{4}-\d{2}-\d{2}$/);
      const titles = r.groups.map((g) => g.title);
      expect(titles.length, r.version).toBeGreaterThan(0);
      expect(titles, r.version).toEqual(GROUPS.filter((g) => titles.includes(g)));
      // Bold is only for platforms, and the parser has recognized them.
      for (const { text } of r.groups.flatMap((g) => g.notes)) {
        expect(text).not.toContain("**");
        expect(text, text).toMatch(/[.!?]$/);
      }
    }
  });
});

describe("parsing", () => {
  it("reads platforms", () => {
    const [g] = parseGroups("### Novità\n\n- **Mac e Windows**: una cosa.\n- Tutti.\n");
    expect(g?.notes).toEqual([
      { platforms: ["Mac", "Windows"], text: "Una cosa." },
      { platforms: [], text: "Tutti." },
    ]);
    expect(PLATFORMS).toContain("Android");
  });

  it("leaves alone what it does not know", () => {
    expect(parseGroups("**Full Changelog**: https://github.com/x")).toEqual([]);
    expect(parseGroups("### A\n- **Linux**: x")[0]?.notes[0]).toEqual({
      platforms: [],
      text: "**Linux**: x",
    });
    expect(parseChangelog("nothing")).toEqual([]);
  });
});

describe("justUpdated", () => {
  beforeEach(() => localStorage.clear());

  it("tells an update once, and never a first installation", () => {
    expect(justUpdated("1.0.0", false)).toBe(false);
    expect(justUpdated("1.0.0", true)).toBe(false);
    expect(justUpdated("1.1.0", true)).toBe(true);
    expect(justUpdated("1.1.0", true)).toBe(false);
  });

  it("tells who updates from a version that did not note it", () => {
    expect(justUpdated("1.1.0", true)).toBe(true);
  });
});
