export const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform);

/** Label of the primary modifier key in shortcut hints. */
export const MOD = isMac ? "⌘" : "Ctrl";
