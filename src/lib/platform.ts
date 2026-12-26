export const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform);

/** The Android app: one screen at a time, touch instead of pointer and keys (docs/ANDROID.md). */
export const isPhone = typeof navigator !== "undefined" && /Android/.test(navigator.userAgent);

/** Where passwords are, for who types one. */
export const KEPT = isPhone
  ? "Resta cifrata su questo telefono, mai nel database o nei log."
  : "Resta nel Portachiavi del sistema, mai nel database o nei log.";

/** Label of the primary modifier key in shortcut hints. */
export const MOD = isMac ? "⌘" : "Ctrl";
