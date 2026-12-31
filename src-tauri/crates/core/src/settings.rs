//! Typed application settings (see `docs/UI_SPEC.md` §12 and `docs/DATA_MODEL.md` §3.10).
//!
//! Settings live in Rust with defaults and validation. The store keeps only the values that
//! differ from the defaults, as flat dotted keys (`appearance.theme`), so adding a setting
//! never needs a migration. Phase 1 covers the *Appearance* section; other sections are added
//! by the phase that introduces their features.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use specta::Type;

use crate::mail::Category;

/// All user settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub appearance: AppearanceSettings,
    pub inbox: InboxSettings,
    pub privacy: PrivacySettings,
    pub updates: UpdateSettings,
    pub gestures: GestureSettings,
    pub compose: ComposeSettings,
    pub general: GeneralSettings,
    pub calendar: CalendarSettings,
    pub contacts: ContactsSettings,
    pub home: HomeSettings,
    pub agents: AgentSettings,
    pub ai: AiSettings,
    pub notifications: NotificationSettings,
    /// Shortcuts changed by the user: action → keys (`docs/UI_SPEC.md` §16).
    pub shortcuts: Shortcuts,
}

/// Reassigned shortcuts, stored as one value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Shortcuts {
    pub custom: Vec<Shortcut>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Shortcut {
    pub action: String,
    pub keys: String,
}

/// What a swipe on a message does (`docs/UI_SPEC.md` §4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum SwipeAction {
    None,
    ToggleRead,
    Archive,
    Trash,
    ToggleStar,
    Move,
    Label,
    Spam,
    Category,
    Snooze,
}

/// Settings → Gestures.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
pub struct GestureSettings {
    pub enabled: bool,
    pub right_short: SwipeAction,
    pub right_long: SwipeAction,
    pub left_short: SwipeAction,
    pub left_long: SwipeAction,
    /// Multiplies the distance to travel: 0.6 (sensitive) ..= 1.6 (firm).
    pub distance: f64,
    /// Swipe by dragging with the mouse too.
    pub mouse: bool,
}

impl Default for GestureSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            right_short: SwipeAction::ToggleRead,
            right_long: SwipeAction::ToggleStar,
            left_short: SwipeAction::Archive,
            left_long: SwipeAction::Trash,
            distance: 1.0,
            mouse: false,
        }
    }
}

/// Settings → Composition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools, reason = "independent user toggles")]
pub struct ComposeSettings {
    /// Seconds to change one's mind after "Invia" (0–60).
    pub undo_seconds: u8,
    /// New windows open full screen.
    pub full_screen: bool,
    /// Ask before sending a message that mentions an attachment without having one.
    pub attachment_reminder: bool,
    /// Point out recipients outside the account's domain when replying to all.
    pub external_warning: bool,
    /// The main reply button answers everybody.
    pub reply_all: bool,
}

impl Default for ComposeSettings {
    fn default() -> Self {
        Self {
            undo_seconds: 10,
            full_screen: false,
            attachment_reminder: true,
            external_warning: false,
            reply_all: false,
        }
    }
}

/// What the app shows when it opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum StartView {
    #[default]
    Inbox,
    /// The page that sums up the day.
    Home,
}

/// Settings → General.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools, reason = "independent user toggles")]
pub struct GeneralSettings {
    pub start: StartView,
    /// "Home" is in the sidebar.
    pub show_home: bool,
    /// Ask before changing many conversations together.
    pub confirm_bulk: bool,
    /// Started with the computer, it stays in the tray without opening the window.
    pub start_hidden: bool,
    /// The log files tell more, to understand a problem.
    pub detailed_logs: bool,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            start: StartView::Inbox,
            show_home: true,
            confirm_bulk: true,
            start_hidden: true,
            detailed_logs: false,
        }
    }
}

/// Settings → Agents (`docs/MCP.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
pub struct AgentSettings {
    /// Listens on 127.0.0.1 for the agents that connect over HTTP, once there is a profile.
    pub http: bool,
    pub port: u16,
    /// How long an agent waits for the user's approval (1–30).
    pub approval_minutes: u8,
    /// Closing the window leaves the app in the tray.
    pub keep_running: bool,
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            http: true,
            port: 47833,
            approval_minutes: 5,
            keep_running: false,
        }
    }
}

/// What a command given to the AI does without asking (`docs/SECURITY.md` §5.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum Autonomy {
    /// Nothing: every change is shown first, and starts with one click.
    #[default]
    Review,
    /// What is easy to take back; it asks before writing to people and deleting.
    Careful,
    /// Everything but deleting for good.
    Free,
}

/// Events found in the mail: tickets, deliveries, appointments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum MailEvents {
    /// Only when the user asks.
    #[default]
    Ask,
    /// Looked for by itself, and proposed.
    Suggest,
    /// And written in the calendar.
    Add,
}

/// Which Claude answers, on a computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum ClaudeModel {
    /// The lightest one that does each thing well.
    #[default]
    Auto,
    Haiku,
    Sonnet,
    Opus,
    Fable,
}

/// How much it thinks before it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum Effort {
    #[default]
    Auto,
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

/// Which Gemini Nano answers, on a phone that has more than one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum NanoModel {
    #[default]
    Auto,
    Fast,
    Full,
    /// The next version, where the phone already has it.
    Preview,
}

/// How the mail already there is read, once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum Archive {
    Off,
    /// A little at a time, leaving room in the limits of the plan.
    #[default]
    Calm,
    /// One question after the other.
    Fast,
}

/// Settings → Intelligenza artificiale (`src/ai` of the app).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
pub struct AiSettings {
    /// What the AI can do is offered in the app.
    pub buttons: bool,
    /// The user agreed to send messages to Claude, from their computers.
    pub claude: bool,
    /// The one commands start with; each can have another.
    pub autonomy: Autonomy,
    pub events: MailEvents,
    /// These are of the device: they do not follow the user to the others.
    pub model: ClaudeModel,
    pub effort: Effort,
    /// For what it reads by itself, message after message.
    pub reader: ClaudeModel,
    pub nano: NanoModel,
    /// Of the device too. On a computer: it answers for the user's phone. On a phone: its
    /// questions go to Claude, on that computer.
    pub relay: bool,
    /// The mail that was there before the AI.
    pub archive: Archive,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            buttons: true,
            claude: false,
            autonomy: Autonomy::Review,
            events: MailEvents::Ask,
            model: ClaudeModel::Auto,
            effort: Effort::Auto,
            reader: ClaudeModel::Auto,
            nano: NanoModel::Auto,
            relay: false,
            archive: Archive::Calm,
        }
    }
}

/// How the sections of the Home are laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum HomeLayout {
    /// Two equal columns.
    #[default]
    Columns,
    /// The first section large, the others beside it.
    Side,
    /// One under the other.
    Single,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum HomeCard {
    /// What matters today, told by the AI when asked.
    Brief,
    Mail,
    Calendar,
    Starred,
    Reminders,
    /// The other categories of the inbox and the drafts, as numbers.
    Counters,
}

/// A section of the Home, in its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HomeSlot {
    pub card: HomeCard,
    pub shown: bool,
}

/// What is behind the Home (`src/features/home/backdrop.tsx`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum Backdrop {
    /// It changes with the hour.
    #[default]
    Sky,
    Dawn,
    Lavender,
    Mint,
    Dunes,
    Peaks,
    Waves,
    Dots,
    Stars,
    Aurora,
    Sunset,
    Ocean,
    Forest,
    Rose,
    Nebula,
    Prism,
    Contours,
    Plain,
}

/// Settings → Appearance → Home (`docs/UI_SPEC.md` §10.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools, reason = "independent user toggles")]
pub struct HomeSettings {
    pub layout: HomeLayout,
    /// Every section once, in order.
    pub cards: Vec<HomeSlot>,
    /// Lines in each section (5–20); 0 for no limit.
    pub rows: u8,
    /// Sections with nothing inside stay in their place.
    pub empty: bool,
    /// The categories in "Da leggere"; at least one.
    pub unread: Vec<Category>,
    /// "Da leggere" goes on with the messages already read.
    pub read: bool,
    /// Backdrops of the two themes.
    pub light: Backdrop,
    pub dark: Backdrop,
    /// The backdrop is behind mail, calendar and contacts too, faintly.
    pub everywhere: bool,
    /// Out of focus there, so that it does not disturb the reading.
    pub blur: bool,
}

const HOME_CARDS: [HomeCard; 6] = [
    HomeCard::Brief,
    HomeCard::Mail,
    HomeCard::Calendar,
    HomeCard::Starred,
    HomeCard::Reminders,
    HomeCard::Counters,
];

impl Default for HomeSettings {
    fn default() -> Self {
        Self {
            layout: HomeLayout::Columns,
            cards: HOME_CARDS.map(|card| HomeSlot { card, shown: true }).into(),
            rows: 10,
            empty: false,
            unread: vec![Category::People],
            read: true,
            light: Backdrop::Sky,
            dark: Backdrop::Sky,
            everywhere: false,
            blur: true,
        }
    }
}

impl HomeSettings {
    /// Every section exactly once: the ones added by a later version go last, but for the one
    /// that sums up the day.
    fn complete(&mut self) {
        let mut seen = Vec::new();
        self.cards.retain(|s| {
            let new = !seen.contains(&s.card);
            seen.push(s.card);
            new
        });
        for card in HOME_CARDS {
            if !seen.contains(&card) {
                let at = if card == HomeCard::Brief {
                    0
                } else {
                    self.cards.len()
                };
                self.cards.insert(at, HomeSlot { card, shown: true });
            }
        }
        if self.rows != 0 {
            self.rows = self.rows.clamp(5, 20);
        }
        self.unread = in_order(&self.unread);
        if self.unread.is_empty() {
            self.unread.push(Category::People);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum CalendarView {
    Day,
    #[default]
    Week,
    Month,
    Agenda,
}

/// Settings → Calendar (`docs/UI_SPEC.md` §12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
pub struct CalendarSettings {
    /// The view it opens with: the last one used.
    pub view: CalendarView,
    /// First day of the week: 0 is Sunday, 1 Monday, 6 Saturday.
    pub week_start: u8,
    /// Working hours, shown lighter than the rest.
    pub day_start: u8,
    pub day_end: u8,
    pub weekends: bool,
    pub week_numbers: bool,
    /// Length of new events, in minutes.
    pub duration: u16,
    /// Reminder of new events, in minutes before; `null` for the calendar's own.
    pub reminder: Option<u32>,
    /// Calendar of new events; `null` for the main one of the first account.
    #[specta(type = Option<specta_typescript::Number>)]
    pub default_calendar: Option<i64>,
    /// Shows the invitations the user declined.
    pub declined: bool,
}

impl Default for CalendarSettings {
    fn default() -> Self {
        Self {
            view: CalendarView::Week,
            week_start: 1,
            day_start: 8,
            day_end: 19,
            weekends: true,
            week_numbers: false,
            duration: 60,
            reminder: None,
            default_calendar: None,
            declined: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum NameOrder {
    #[default]
    Given,
    Family,
}

/// Settings → Contacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ContactsSettings {
    pub sort: NameOrder,
}

/// What to do with the remote images of messages (`docs/SECURITY.md` §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum RemoteImages {
    /// Never load them and do not offer to.
    Block,
    /// Blocked until the user loads them, once or always for a sender.
    #[default]
    Ask,
    /// Load them in every message.
    Allow,
}

/// Settings → Privacy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
pub struct PrivacySettings {
    pub remote_images: RemoteImages,
    /// Leaves out the invisible images that only tell who opened a message, also when the
    /// others are loaded.
    pub block_trackers: bool,
    pub avatars: AvatarSources,
    /// Takes out of the links the parameters that only follow who opens them.
    pub clean_links: bool,
}

impl Default for PrivacySettings {
    fn default() -> Self {
        Self {
            remote_images: RemoteImages::default(),
            block_trackers: true,
            avatars: AvatarSources::default(),
            clean_links: true,
        }
    }
}

/// Services asked for sender pictures (`docs/SECURITY.md` §4.1). Each one can be turned off:
/// from then on it receives no request at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools, reason = "one switch per service")]
pub struct AvatarSources {
    pub gravatar: bool,
    pub libravatar: bool,
    pub bimi: bool,
    pub favicon: bool,
}

impl Default for AvatarSources {
    fn default() -> Self {
        Self {
            gravatar: true,
            libravatar: true,
            bimi: true,
            favicon: true,
        }
    }
}

/// How the Smart Inbox shows the inbox (`docs/UI_SPEC.md` §4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum InboxLayout {
    /// Categories one under the other, a few messages each.
    #[default]
    Sections,
    /// Chips on top of the list that filter by category.
    Tabs,
    /// One chronological list.
    Classic,
}

/// Each category once, in the usual order.
fn in_order(chosen: &[Category]) -> Vec<Category> {
    Category::ALL
        .into_iter()
        .filter(|c| chosen.contains(c))
        .collect()
}

/// Settings → Notifications (`docs/UI_SPEC.md` §18).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools, reason = "independent user toggles")]
pub struct NotificationSettings {
    /// New mail.
    pub mail: bool,
    /// Everything that arrives, also what the filters of the provider keep out of the inbox.
    pub everything: bool,
    /// Otherwise, only of these categories.
    pub categories: Vec<Category>,
    /// Accounts that stay silent.
    #[specta(type = Vec<specta_typescript::Number>)]
    pub muted: Vec<i64>,
    /// Subject and start of the message, not only who wrote.
    pub preview: bool,
    /// Reminders of the events.
    pub events: bool,
    /// Conversations that come back with "Ricorda dopo".
    pub reminders: bool,
    pub sound: bool,
    /// Quiet hours: from `quiet_from` to `quiet_to`, also across midnight.
    pub quiet: bool,
    pub quiet_from: u8,
    pub quiet_to: u8,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            mail: true,
            everything: false,
            categories: vec![Category::People],
            muted: Vec::new(),
            preview: true,
            events: true,
            reminders: true,
            sound: true,
            quiet: false,
            quiet_from: 22,
            quiet_to: 8,
        }
    }
}

impl NotificationSettings {
    /// Whether an hour of the day is a quiet one.
    #[must_use]
    pub fn silent_at(&self, hour: u8) -> bool {
        let (from, to) = (self.quiet_from, self.quiet_to);
        self.quiet
            && if from <= to {
                (from..to).contains(&hour)
            } else {
                hour >= from || hour < to
            }
    }
}

/// What is shown after the open conversation leaves the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum AfterAction {
    #[default]
    Next,
    Previous,
    /// Nothing: back to the list.
    List,
}

/// Settings → Inbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
pub struct InboxSettings {
    pub layout: InboxLayout,
    /// Messages shown in each section (3–20).
    pub per_section: u8,
    /// Read messages of every category gather in a "Lette" group at the bottom.
    pub read_group: bool,
    /// Seconds before an open message becomes read; `null` for never by itself.
    pub read_after: Option<u8>,
    pub after_action: AfterAction,
    /// In a conversation the latest message comes first.
    pub newest_first: bool,
}

impl Default for InboxSettings {
    fn default() -> Self {
        Self {
            layout: InboxLayout::Sections,
            per_section: 5,
            read_group: true,
            read_after: Some(0),
            after_action: AfterAction::Next,
            newest_first: false,
        }
    }
}

/// Settings → Updates (`docs/UI_SPEC.md` §12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
pub struct UpdateSettings {
    /// Look for a new version at startup and every 24 hours. It only notifies: installing
    /// always needs the user's click.
    pub auto_check: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self { auto_check: true }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum ThemePreference {
    /// Follows the operating system, also while the app is open.
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

/// How a message shows which account it belongs to, in multi-account views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum AccountIndicator {
    #[default]
    Stripe,
    Dot,
    Ring,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum ReadingPane {
    #[default]
    Right,
    Bottom,
    Off,
}

/// The colors of whatever the AI does (`src/styles/globals.css`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum AiTone {
    #[default]
    Aurora,
    Nebula,
    Night,
}

/// How much the windows take the color of the backdrop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub enum WindowTone {
    #[default]
    Neutral,
    Soft,
    Strong,
}

/// Accent color as OKLCH components.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OklchColor {
    /// Lightness, 0..=1.
    pub l: f64,
    /// Chroma, 0..=0.37.
    pub c: f64,
    /// Hue in degrees, 0..360.
    pub h: f64,
}

impl OklchColor {
    pub const DEFAULT_ACCENT: Self = Self {
        l: 0.55,
        c: 0.19,
        h: 260.0,
    };

    /// Clamps components to the ranges the UI can render legibly.
    #[must_use]
    pub fn clamped(self) -> Self {
        Self {
            l: self.l.clamp(0.35, 0.75),
            c: self.c.clamp(0.0, 0.3),
            h: self.h.rem_euclid(360.0),
        }
    }
}

impl Default for OklchColor {
    fn default() -> Self {
        Self::DEFAULT_ACCENT
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default, rename_all = "camelCase")]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent user toggles, not a state machine"
)]
pub struct AppearanceSettings {
    pub theme: ThemePreference,
    pub accent: OklchColor,
    pub density: Density,
    /// Interface text scale, 0.9..=1.25.
    pub ui_scale: f64,
    /// Snippet lines in the message list, 0..=2.
    pub preview_lines: u8,
    pub show_avatars: bool,
    pub show_attachment_chips: bool,
    pub account_indicator: AccountIndicator,
    pub reading_pane: ReadingPane,
    pub sidebar_collapsed: bool,
    pub reduce_motion: bool,
    /// Messages made for a white page change their colors in the dark theme.
    pub dark_mail: bool,
    /// The colors of the AI in the two themes.
    pub ai_light: AiTone,
    pub ai_dark: AiTone,
    pub window_tone: WindowTone,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::System,
            accent: OklchColor::DEFAULT_ACCENT,
            density: Density::Comfortable,
            ui_scale: 1.0,
            preview_lines: 1,
            show_avatars: true,
            show_attachment_chips: true,
            account_indicator: AccountIndicator::Stripe,
            reading_pane: ReadingPane::Right,
            sidebar_collapsed: false,
            reduce_motion: false,
            dark_mail: true,
            ai_light: AiTone::Aurora,
            ai_dark: AiTone::Nebula,
            window_tone: WindowTone::Neutral,
        }
    }
}

impl Settings {
    /// Returns a copy with every value forced into its valid range.
    #[must_use]
    pub fn validated(mut self) -> Self {
        let a = &mut self.appearance;
        a.accent = a.accent.clamped();
        a.ui_scale = if a.ui_scale.is_finite() {
            a.ui_scale.clamp(0.9, 1.25)
        } else {
            1.0
        };
        a.preview_lines = a.preview_lines.min(2);
        self.compose.undo_seconds = self.compose.undo_seconds.min(60);
        self.gestures.distance = if self.gestures.distance.is_finite() {
            self.gestures.distance.clamp(0.6, 1.6)
        } else {
            1.0
        };
        self.inbox.per_section = self.inbox.per_section.clamp(3, 20);
        self.inbox.read_after = self.inbox.read_after.map(|s| s.min(30));
        let n = &mut self.notifications;
        n.categories = in_order(&n.categories);
        n.quiet_from = n.quiet_from.min(23);
        n.quiet_to = n.quiet_to.min(23);
        let c = &mut self.calendar;
        if !matches!(c.week_start, 0 | 1 | 6) {
            c.week_start = 1;
        }
        c.day_start = c.day_start.min(22);
        c.day_end = c.day_end.clamp(c.day_start + 1, 24);
        c.duration = c.duration.clamp(5, 24 * 60);
        self.home.complete();
        let a = &mut self.agents;
        a.approval_minutes = a.approval_minutes.clamp(1, 30);
        // The ports below are reserved to the system.
        if a.port < 1024 {
            a.port = AgentSettings::default().port;
        }
        self
    }

    /// Flattens the settings into dotted keys, keeping only values that differ from the defaults.
    pub fn to_overrides(&self) -> Result<BTreeMap<String, Value>, serde_json::Error> {
        let current = serde_json::to_value(self)?;
        let defaults = serde_json::to_value(Self::default())?;
        let mut out = BTreeMap::new();
        flatten_diff("", &current, &defaults, &mut out);
        Ok(out)
    }

    /// Rebuilds settings from stored overrides. Unknown or invalid keys are skipped, so a
    /// downgrade or a renamed setting never prevents the app from starting.
    pub fn from_overrides<'a>(overrides: impl IntoIterator<Item = (&'a str, Value)>) -> Self {
        let Ok(mut root) = serde_json::to_value(Self::default()) else {
            return Self::default();
        };
        for (key, value) in overrides {
            let mut candidate = root.clone();
            if set_path(&mut candidate, key, value)
                && serde_json::from_value::<Self>(candidate.clone()).is_ok()
            {
                root = candidate;
            }
        }
        serde_json::from_value::<Self>(root)
            .unwrap_or_default()
            .validated()
    }
}

fn flatten_diff(
    prefix: &str,
    current: &Value,
    defaults: &Value,
    out: &mut BTreeMap<String, Value>,
) {
    match (current, defaults) {
        // Recurse into objects, except leaf structs like colors which are stored whole.
        (Value::Object(cur), Value::Object(def)) if !is_leaf_object(cur) => {
            for (k, v) in cur {
                let key = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten_diff(&key, v, def.get(k).unwrap_or(&Value::Null), out);
            }
        }
        _ => {
            if current != defaults {
                out.insert(prefix.to_owned(), current.clone());
            }
        }
    }
}

/// Objects made only of scalars (e.g. an OKLCH color) are stored as one value.
fn is_leaf_object(map: &Map<String, Value>) -> bool {
    !map.is_empty() && map.values().all(Value::is_number)
}

fn set_path(root: &mut Value, dotted: &str, value: Value) -> bool {
    let mut node = root;
    let mut parts = dotted.split('.').peekable();
    while let Some(part) = parts.next() {
        let Value::Object(map) = node else {
            return false;
        };
        if parts.peek().is_none() {
            if !map.contains_key(part) {
                return false;
            }
            map.insert(part.to_owned(), value);
            return true;
        }
        match map.get_mut(part) {
            Some(next) => node = next,
            None => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The exact shape `save_settings` receives from the frontend (`src/lib/settings-model.ts`),
    /// and what `get_settings` sends back: the two sides must agree on every key.
    #[test]
    fn accepts_and_produces_the_frontend_shape() {
        let from_frontend = json!({
            "appearance": {
                "theme": "dark",
                "accent": { "l": 0.5, "c": 0.19, "h": 150.0 },
                "density": "compact",
                "uiScale": 1.1,
                "previewLines": 2,
                "showAvatars": false,
                "showAttachmentChips": true,
                "accountIndicator": "ring",
                "readingPane": "bottom",
                "sidebarCollapsed": true,
                "reduceMotion": true,
                "darkMail": false,
                "aiLight": "night",
                "aiDark": "aurora",
                "windowTone": "soft"
            },
            "inbox": {
                "layout": "tabs", "perSection": 8, "readGroup": false, "readAfter": null,
                "afterAction": "list", "newestFirst": true
            },
            "privacy": {
                "remoteImages": "block", "blockTrackers": false,
                "avatars": { "gravatar": false, "libravatar": true, "bimi": true, "favicon": false },
                "cleanLinks": false
            },
            "updates": { "autoCheck": false },
            "gestures": {
                "enabled": true, "rightShort": "toggleRead", "rightLong": "spam",
                "leftShort": "archive", "leftLong": "none", "distance": 1.2, "mouse": true
            },
            "compose": {
                "undoSeconds": 60, "fullScreen": true, "attachmentReminder": false,
                "externalWarning": true, "replyAll": true
            },
            "general": {
                "start": "home", "showHome": true, "confirmBulk": false, "startHidden": false,
                "detailedLogs": true
            },
            "notifications": {
                "mail": true, "everything": true, "categories": ["people", "newsletters"], "muted": [3],
                "preview": false, "events": false, "reminders": true, "sound": false,
                "quiet": true, "quietFrom": 23, "quietTo": 7
            },
            "calendar": {
                "view": "month", "weekStart": 0, "dayStart": 9, "dayEnd": 18, "weekends": false,
                "weekNumbers": true, "duration": 30, "reminder": 10, "defaultCalendar": 4,
                "declined": true
            },
            "contacts": { "sort": "family" },
            "home": {
                "layout": "side",
                "cards": [
                    { "card": "calendar", "shown": true }, { "card": "mail", "shown": true },
                    { "card": "counters", "shown": false }, { "card": "starred", "shown": true },
                    { "card": "reminders", "shown": true }, { "card": "brief", "shown": true }
                ],
                "rows": 0, "empty": true, "unread": ["people", "communications"], "read": false,
                "light": "dunes", "dark": "stars", "everywhere": true, "blur": false
            },
            "agents": {
                "http": false, "port": 50000, "approvalMinutes": 10, "keepRunning": true
            },
            "ai": {
                "buttons": false, "claude": true, "autonomy": "careful", "events": "suggest",
                "model": "opus", "effort": "xhigh", "reader": "haiku", "nano": "fast",
                "relay": true, "archive": "fast"
            },
            "shortcuts": { "custom": [{ "action": "archive", "keys": "y" }] }
        });
        let parsed: Settings = serde_json::from_value(from_frontend.clone()).unwrap();
        assert_eq!(parsed.appearance.theme, ThemePreference::Dark);
        assert!(parsed.appearance.sidebar_collapsed);
        assert_eq!(serde_json::to_value(&parsed).unwrap(), from_frontend);
    }

    #[test]
    fn defaults_have_no_overrides() {
        assert!(Settings::default().to_overrides().unwrap().is_empty());
    }

    #[test]
    fn overrides_round_trip() {
        let mut s = Settings::default();
        s.appearance.theme = ThemePreference::Dark;
        s.appearance.accent = OklchColor {
            l: 0.6,
            c: 0.15,
            h: 30.0,
        };
        s.appearance.sidebar_collapsed = true;
        let overrides = s.to_overrides().unwrap();
        assert_eq!(overrides.len(), 3);
        assert_eq!(overrides["appearance.theme"], json!("dark"));
        assert_eq!(
            overrides["appearance.accent"],
            json!({"l": 0.6, "c": 0.15, "h": 30.0})
        );

        let back = Settings::from_overrides(overrides.iter().map(|(k, v)| (k.as_str(), v.clone())));
        assert_eq!(back, s);
    }

    #[test]
    fn unknown_or_invalid_keys_are_ignored() {
        let s = Settings::from_overrides([
            ("appearance.theme", json!("neon")),
            ("appearance.nope", json!(1)),
            ("removed.section", json!(true)),
            ("appearance.density", json!("compact")),
        ]);
        assert_eq!(s.appearance.theme, ThemePreference::System);
        assert_eq!(s.appearance.density, Density::Compact);
    }

    #[test]
    fn the_home_has_every_section_once() {
        let s = Settings::from_overrides([(
            "home.cards",
            json!([
                { "card": "calendar", "shown": false }, { "card": "calendar", "shown": true }
            ]),
        )]);
        let cards = &s.home.cards;
        assert_eq!(cards.len(), HOME_CARDS.len());
        assert_eq!(cards[0].card, HomeCard::Brief, "new, and on top");
        assert_eq!((cards[1].card, cards[1].shown), (HomeCard::Calendar, false));
        assert_eq!(cards[2].card, HomeCard::Mail);
    }

    #[test]
    fn quiet_hours_cross_midnight() {
        let mut n = NotificationSettings::default();
        assert!(!n.silent_at(23), "off");
        n.quiet = true;
        let night: Vec<u8> = (0..24).filter(|h| n.silent_at(*h)).collect();
        assert_eq!(night, [0, 1, 2, 3, 4, 5, 6, 7, 22, 23]);
        (n.quiet_from, n.quiet_to) = (13, 15);
        assert!(n.silent_at(13) && n.silent_at(14) && !n.silent_at(15) && !n.silent_at(0));
    }

    #[test]
    fn the_home_always_shows_some_mail() {
        let of = |list: Value| {
            Settings::from_overrides([("home.unread", list)])
                .home
                .unread
        };
        assert_eq!(of(json!([])), [Category::People]);
        assert_eq!(
            of(json!(["newsletters", "people", "people"])),
            [Category::People, Category::Newsletters]
        );
    }

    #[test]
    fn values_are_clamped() {
        let s = Settings::from_overrides([
            ("appearance.uiScale", json!(3.0)),
            ("appearance.previewLines", json!(9)),
            ("appearance.accent", json!({"l": 0.1, "c": 0.9, "h": -20.0})),
        ]);
        assert!((s.appearance.ui_scale - 1.25).abs() < f64::EPSILON);
        assert_eq!(s.appearance.preview_lines, 2);
        assert!((s.appearance.accent.l - 0.35).abs() < f64::EPSILON);
        assert!((s.appearance.accent.h - 340.0).abs() < f64::EPSILON);
    }
}
