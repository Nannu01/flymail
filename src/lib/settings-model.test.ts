import { DEFAULT_SETTINGS, normalizeSettings } from "./settings-model";

describe("normalizeSettings", () => {
  it("fills missing fields with defaults", () => {
    expect(normalizeSettings(undefined)).toEqual(DEFAULT_SETTINGS);
  });

  it("replaces null numbers coming from the backend", () => {
    const s = normalizeSettings({
      appearance: {
        ...DEFAULT_SETTINGS.appearance,
        uiScale: null,
        accent: { l: null, c: 0.1, h: 30 },
      },
    });
    expect(s.appearance.uiScale).toBe(1);
    expect(s.appearance.accent).toEqual({ l: 0.55, c: 0.1, h: 30 });
  });

  it("keeps stored values", () => {
    const s = normalizeSettings({
      appearance: { ...DEFAULT_SETTINGS.appearance, theme: "dark", density: "compact" },
    });
    expect(s.appearance.theme).toBe("dark");
    expect(s.appearance.density).toBe("compact");
  });
});
