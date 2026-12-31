/**
 * Settings as the UI uses them: the generated `Settings_Serialize` type with numbers made
 * non-nullable (Rust serializes non-finite floats as null, which never happens after validation).
 */
import type {
  AgentSettings_Serialize,
  AiSettings_Serialize,
  AppearanceSettings_Serialize,
  CalendarSettings_Serialize,
  ComposeSettings,
  ContactsSettings_Serialize,
  GeneralSettings_Serialize,
  GestureSettings,
  HomeSettings_Serialize,
  Shortcut,
  InboxSettings_Serialize,
  NotificationSettings_Serialize,
  OklchColor,
  PrivacySettings,
  Settings_Serialize,
} from "@/lib/bindings";

export type Accent = { l: number; c: number; h: number };
export type Appearance = Omit<
  AppearanceSettings_Serialize,
  "accent" | "uiScale" | "sidebarCollapsed"
> & {
  accent: Accent;
  uiScale: number;
};
export type Inbox = InboxSettings_Serialize;
export type AvatarSources = Required<NonNullable<PrivacySettings["avatars"]>>;
export type Privacy = {
  remoteImages: NonNullable<PrivacySettings["remoteImages"]>;
  blockTrackers: boolean;
  avatars: AvatarSources;
  cleanLinks: boolean;
};
export type Gestures = Omit<Required<GestureSettings>, "distance"> & { distance: number };
export type ComposePrefs = Required<ComposeSettings>;
export type CalendarPrefs = CalendarSettings_Serialize;
export type HomePrefs = HomeSettings_Serialize;
export type AppSettings = {
  general: GeneralSettings_Serialize;
  calendar: CalendarPrefs;
  contacts: ContactsSettings_Serialize;
  home: HomePrefs;
  agents: AgentSettings_Serialize;
  ai: AiSettings_Serialize;
  notifications: NotificationSettings_Serialize;
  /** The sidebar is apart: see `useSidebarCollapsed`. */
  appearance: Appearance & { sidebarCollapsed: boolean };
  inbox: Inbox;
  privacy: Privacy;
  updates: { autoCheck: boolean };
  gestures: Gestures;
  compose: ComposePrefs;
  shortcuts: { custom: Shortcut[] };
};

export const DEFAULT_ACCENT: Accent = { l: 0.55, c: 0.19, h: 260 };

export const DEFAULT_SETTINGS: AppSettings = {
  general: {
    start: "inbox",
    showHome: true,
    confirmBulk: true,
    startHidden: true,
    detailedLogs: false,
  },
  notifications: {
    mail: true,
    everything: false,
    categories: ["people"],
    muted: [],
    preview: true,
    events: true,
    reminders: true,
    sound: true,
    quiet: false,
    quietFrom: 22,
    quietTo: 8,
  },
  calendar: {
    view: "week",
    weekStart: 1,
    dayStart: 8,
    dayEnd: 19,
    weekends: true,
    weekNumbers: false,
    duration: 60,
    reminder: null,
    defaultCalendar: null,
    declined: false,
  },
  contacts: { sort: "given" },
  home: {
    layout: "columns",
    cards: [
      { card: "brief", shown: true },
      { card: "mail", shown: true },
      { card: "calendar", shown: true },
      { card: "starred", shown: true },
      { card: "reminders", shown: true },
      { card: "counters", shown: true },
    ],
    rows: 10,
    empty: false,
    unread: ["people"],
    read: true,
    light: "sky",
    dark: "sky",
    everywhere: false,
    blur: true,
  },
  appearance: {
    theme: "system",
    accent: DEFAULT_ACCENT,
    density: "comfortable",
    uiScale: 1,
    previewLines: 1,
    showAvatars: true,
    showAttachmentChips: true,
    accountIndicator: "stripe",
    readingPane: "right",
    sidebarCollapsed: false,
    reduceMotion: false,
    darkMail: true,
    aiLight: "aurora",
    aiDark: "nebula",
    windowTone: "neutral",
  },
  inbox: {
    layout: "sections",
    perSection: 5,
    readGroup: true,
    readAfter: 0,
    afterAction: "next",
    newestFirst: false,
  },
  privacy: {
    remoteImages: "ask",
    blockTrackers: true,
    avatars: { gravatar: true, libravatar: true, bimi: true, favicon: true },
    cleanLinks: true,
  },
  updates: { autoCheck: true },
  gestures: {
    enabled: true,
    rightShort: "toggleRead",
    rightLong: "toggleStar",
    leftShort: "archive",
    leftLong: "trash",
    distance: 1,
    mouse: false,
  },
  compose: {
    undoSeconds: 10,
    fullScreen: false,
    attachmentReminder: true,
    externalWarning: false,
    replyAll: false,
  },
  shortcuts: { custom: [] },
  agents: { http: true, port: 47833, approvalMinutes: 5, keepRunning: false },
  ai: {
    buttons: true,
    claude: false,
    autonomy: "review",
    events: "ask",
    model: "auto",
    effort: "auto",
    reader: "auto",
    nano: "auto",
    relay: false,
    archive: "calm",
  },
};

function num(value: number | null | undefined, fallback: number): number {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

function accent(value: OklchColor | undefined): Accent {
  return {
    l: num(value?.l, DEFAULT_ACCENT.l),
    c: num(value?.c, DEFAULT_ACCENT.c),
    h: num(value?.h, DEFAULT_ACCENT.h),
  };
}

export function normalizeSettings(s: Partial<Settings_Serialize> | undefined): AppSettings {
  const a = { ...DEFAULT_SETTINGS.appearance, ...(s?.appearance ?? {}) };
  return {
    general: { ...DEFAULT_SETTINGS.general, ...(s?.general ?? {}) },
    calendar: { ...DEFAULT_SETTINGS.calendar, ...(s?.calendar ?? {}) },
    contacts: { ...DEFAULT_SETTINGS.contacts, ...(s?.contacts ?? {}) },
    agents: { ...DEFAULT_SETTINGS.agents, ...(s?.agents ?? {}) },
    ai: { ...DEFAULT_SETTINGS.ai, ...(s?.ai ?? {}) },
    notifications: { ...DEFAULT_SETTINGS.notifications, ...(s?.notifications ?? {}) },
    home: { ...DEFAULT_SETTINGS.home, ...(s?.home ?? {}) },
    appearance: {
      ...a,
      accent: accent(s?.appearance?.accent),
      uiScale: num(s?.appearance?.uiScale, 1),
    },
    inbox: { ...DEFAULT_SETTINGS.inbox, ...(s?.inbox ?? {}) },
    privacy: {
      remoteImages: s?.privacy?.remoteImages ?? DEFAULT_SETTINGS.privacy.remoteImages,
      blockTrackers: s?.privacy?.blockTrackers ?? DEFAULT_SETTINGS.privacy.blockTrackers,
      avatars: { ...DEFAULT_SETTINGS.privacy.avatars, ...(s?.privacy?.avatars ?? {}) },
      cleanLinks: s?.privacy?.cleanLinks ?? DEFAULT_SETTINGS.privacy.cleanLinks,
    },
    updates: { ...DEFAULT_SETTINGS.updates, ...(s?.updates ?? {}) },
    gestures: {
      ...DEFAULT_SETTINGS.gestures,
      ...(s?.gestures ?? {}),
      distance: num(s?.gestures?.distance, 1),
    },
    compose: { ...DEFAULT_SETTINGS.compose, ...(s?.compose ?? {}) },
    shortcuts: { custom: s?.shortcuts?.custom ?? [] },
  };
}
