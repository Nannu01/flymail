/**
 * Bridge to the Rust backend. Inside Tauri it calls the generated commands; in a plain
 * browser (Vite preview, unit tests) it falls back to an in-memory mock so the UI still runs.
 */
import { Channel } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";

import { mockAgents } from "@/features/agents/mock-agents";
import { mockAi } from "@/features/ai/mock-ai";
import { mockCompose } from "@/features/compose/mock-compose";
import { mockDevices } from "@/features/devices/mock-devices";
import { mockServers } from "@/features/accounts/mock-servers";
import { mockCalendar } from "@/features/calendar/mock-calendar";
import { mockContacts } from "@/features/contacts/mock-contacts";
import { mockMail } from "@/features/mail/mock-backend";
import {
  commands,
  type AiCheck_Serialize,
  type AiComputer_Serialize,
  type AiProgress_Serialize,
  type AiDraft_Serialize,
  type AiStatus_Serialize,
  type AiTask,
  type Brief_Serialize,
  type Command,
  type Found_Serialize,
  type MailFindings_Serialize,
  type QuickReply,
  type AiSearch_Serialize,
  type FoundKind_Serialize as FoundKind,
  type FoundState,
  type FoundCounts_Serialize,
  type PhoneModel_Serialize,
  type Report_Serialize,
  type Step_Serialize,
  type Account_Serialize,
  type AccountElsewhere_Serialize,
  type DeviceStatus_Serialize,
  type ActivityFilter_Serialize,
  type AgentClient,
  type AgentCall_Serialize,
  type AgentProfile_Serialize,
  type Approval_Serialize,
  type ClientStatus_Serialize,
  type LinkCheck,
  type FreshToken,
  type ProfileSettings,
  type ServerStatus_Serialize,
  type AccountServers_Serialize,
  type ConnectOutcome_Serialize,
  type Discovered_Serialize,
  type MailServerInput_Serialize,
  type ProbeResult_Serialize,
  type Protocol,
  type ServerConfig_Serialize,
  type Address_Serialize,
  type AddressBook,
  type Answer,
  type Calendar_Serialize,
  type ContactFields_Serialize,
  type Contact_Serialize,
  type DavServers,
  type EventDetail_Serialize,
  type EventFields_Serialize,
  type Invite_Serialize,
  type Occurrence_Serialize,
  type PimStatus_Serialize,
  type Scope,
  type Services,
  type AppInfo,
  type ImportedSettings,
  type SystemStatus_Serialize,
  type NoticeStyle,
  type PhoneRequest,
  type PhoneStatus,
  type QrCode,
  type Scanned_Serialize,
  type CommandError,
  type InstallProgress_Deserialize,
  type InstallProgress_Serialize,
  type Settings_Serialize,
  type UpdateCheck_Serialize,
  type Category,
  type CategoryChange,
  type CategoryCount,
  type CategoryRule,
  type Lessons,
  type CategoryScope,
  type Cursor,
  type DraftFile_Serialize,
  type DraftInput_Serialize,
  type DraftMode,
  type Draft_Serialize,
  type FilePreview,
  type Folder_Serialize,
  type GoogleClientInfo_Serialize,
  type ImageScope,
  type ImagesAllowed,
  type LabelUse,
  type MessageBody,
  type SaveAllOutcome,
  type SaveOutcome,
  type SearchResults_Serialize,
  type Signature,
  type SyncProgress,
  type Template_Serialize,
  type ThreadAction,
  type Thread_Serialize,
  type Unsubscribed,
  type ThreadDetail_Serialize,
  type ThreadListQuery_Deserialize,
  type UpdateInfo_Serialize,
} from "@/lib/bindings";
import { isPhone } from "@/lib/platform";
import { DEFAULT_SETTINGS, normalizeSettings, type AppSettings } from "@/lib/settings-model";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const MOCK_KEY = "flymail.mock.settings";
const MOCK_TOKEN = "flymail.mock.update-token";
const MOCK_GOOGLE = "flymail.mock.google-client";
const MOCK_UPDATE_INFO: UpdateInfo_Serialize = {
  currentVersion: "0.1.0-browser",
  repository: "Nannu01/flymail",
  tokenSaved: false,
  tokenExpires: null,
};

function mockError(kind: CommandError["kind"]): CommandError {
  return { kind, message: kind };
}

const mockPhone: PhoneStatus = {
  notifications: false,
  unrestricted: false,
  alwaysOn: false,
  every: 5,
  noticeStyle: "line",
  insets: [28, 0, 20, 0],
};
const mockSystem: SystemStatus_Serialize = { autostart: false, mailApp: false };

export const api = {
  async appInfo(): Promise<AppInfo> {
    if (isTauri) return commands.appInfo();
    return {
      version: "0.1.0-browser",
      platform: "browser",
      database: { status: "ready", cipherVersion: "mock", schemaVersion: 1 },
    };
  },

  async getSettings(): Promise<AppSettings> {
    if (isTauri) return normalizeSettings(await commands.getSettings());
    const raw = localStorage.getItem(MOCK_KEY);
    return raw ? normalizeSettings(JSON.parse(raw) as Settings_Serialize) : DEFAULT_SETTINGS;
  },

  async saveSettings(settings: AppSettings): Promise<AppSettings> {
    if (isTauri) return normalizeSettings(await commands.saveSettings(settings));
    localStorage.setItem(MOCK_KEY, JSON.stringify(settings));
    return settings;
  },

  updates: {
    async info(): Promise<UpdateInfo_Serialize> {
      if (isTauri) return commands.updateInfo();
      return { ...MOCK_UPDATE_INFO, tokenSaved: localStorage.getItem(MOCK_TOKEN) !== null };
    },
    async saveToken(token: string): Promise<UpdateInfo_Serialize> {
      if (isTauri) return commands.saveUpdateToken(token);
      if (!/^(github_pat_|ghp_)\w+$/.test(token.trim())) throw mockError("updateBadToken");
      localStorage.setItem(MOCK_TOKEN, "1");
      return { ...MOCK_UPDATE_INFO, tokenSaved: true };
    },
    async removeToken(): Promise<UpdateInfo_Serialize> {
      if (isTauri) return commands.removeUpdateToken();
      localStorage.removeItem(MOCK_TOKEN);
      return { ...MOCK_UPDATE_INFO, tokenSaved: false };
    },
    async check(): Promise<UpdateCheck_Serialize> {
      if (isTauri) return commands.checkForUpdate();
      if (localStorage.getItem(MOCK_TOKEN) === null) throw mockError("updateNoToken");
      return { status: "upToDate", version: MOCK_UPDATE_INFO.currentVersion };
    },
    async install(onProgress: (event: InstallProgress_Serialize) => void): Promise<void> {
      if (!isTauri) throw mockError("updateInvalid");
      const channel = new Channel<InstallProgress_Serialize>();
      channel.onmessage = onProgress;
      // The backend serializes the `_Serialize` shape; the generated parameter type is the
      // (looser) `_Deserialize` one.
      await commands.installUpdate(channel as unknown as Channel<InstallProgress_Deserialize>);
    },
  },

  mail: {
    async accounts(): Promise<Account_Serialize[]> {
      return isTauri ? commands.listAccounts() : mockMail.listAccounts();
    },
    async folders(): Promise<Folder_Serialize[]> {
      return isTauri ? commands.listFolders() : mockMail.listFolders();
    },
    async threads(query: ThreadListQuery_Deserialize): Promise<Thread_Serialize[]> {
      return isTauri ? commands.listThreads(query) : mockMail.listThreads(query);
    },
    async categoryCounts(folders: number[]): Promise<CategoryCount[]> {
      return isTauri ? commands.categoryCounts(folders) : mockMail.categoryCounts(folders);
    },
    async thread(id: number): Promise<ThreadDetail_Serialize> {
      return isTauri ? commands.getThread(id) : mockMail.getThread(id);
    },
    async body(id: number): Promise<MessageBody> {
      return isTauri ? commands.getMessageBody(id) : mockMail.getMessageBody(id);
    },
    async showRemoteImages(message: number, scope: ImageScope): Promise<void> {
      if (isTauri) await commands.showRemoteImages(message, scope);
    },
    async syncStatus(): Promise<SyncProgress[]> {
      return isTauri ? commands.syncStatus() : [];
    },
    async syncNow(account: number | null = null): Promise<void> {
      if (isTauri) await commands.syncNow(account);
    },
    /** Waits for the end; the accounts it did not work for. */
    async refresh(account: number | null): Promise<number[]> {
      if (isTauri) return commands.refreshMail(account);
      await new Promise((r) => setTimeout(r, 1200));
      return [];
    },
    async saveAttachment(id: number, force = false): Promise<SaveOutcome> {
      if (!isTauri) return { outcome: "cancelled" };
      return commands.saveAttachment(id, force);
    },
    async setCategory(
      threads: number[],
      category: Category,
      scope: CategoryScope,
    ): Promise<CategoryChange> {
      return isTauri
        ? commands.setCategory(threads, category, scope)
        : mockMail.setCategory(threads, category, scope);
    },
    /** False if it is too late. */
    async undoCategory(change: number): Promise<boolean> {
      return isTauri ? commands.undoCategory(change) : mockMail.undoCategory(change);
    },
    async unsubscribe(message: number): Promise<Unsubscribed> {
      return isTauri ? commands.unsubscribe(message) : mockMail.unsubscribe(message);
    },
    async categoryRules(): Promise<CategoryRule[]> {
      return isTauri ? commands.listCategoryRules() : mockMail.listCategoryRules();
    },
    async deleteCategoryRule(id: number): Promise<void> {
      if (isTauri) await commands.deleteCategoryRule(id);
      else await mockMail.deleteCategoryRule(id);
    },
    async lessons(): Promise<Lessons> {
      return isTauri ? commands.listLessons() : mockMail.listLessons();
    },
    async forgetLesson(id: number): Promise<void> {
      if (isTauri) await commands.forgetLesson(id);
      else mockMail.forgetLesson(id);
    },
    async forgetSpamLesson(sender: string): Promise<void> {
      if (isTauri) await commands.forgetSpamLesson(sender);
      else mockMail.forgetSpamLesson(sender);
    },
    async search(
      query: string,
      after: Cursor | null,
      limit: number,
    ): Promise<SearchResults_Serialize> {
      return isTauri
        ? commands.searchMail(query, after, limit)
        : mockMail.searchMail(query, after, limit);
    },
    async previewAttachment(id: number): Promise<FilePreview> {
      return isTauri ? commands.previewAttachment(id) : mockMail.previewAttachment(id);
    },
    async imagesAllowed(): Promise<ImagesAllowed[]> {
      return isTauri ? commands.listImagesAllowed() : [];
    },
    async removeImagesAllowed(id: number): Promise<void> {
      if (isTauri) await commands.removeImagesAllowed(id);
    },
    async saveAllAttachments(message: number): Promise<SaveAllOutcome> {
      if (!isTauri) return { cancelled: true, saved: 0, skipped: [] };
      return commands.saveAllAttachments(message);
    },
  },

  actions: {
    /** Applies an action to conversations; the result undoes it. */
    async run(threads: number[], action: ThreadAction): Promise<number[]> {
      return isTauri ? commands.actOnThreads(threads, action) : mockMail.act(threads, action);
    },
    /** Marks as read everything in some folders, or only a category of theirs. */
    async readAll(folders: number[], category: Category | null): Promise<number[]> {
      return isTauri
        ? commands.markAllRead(folders, category)
        : mockMail.markAllRead(folders, category);
    },
    async undo(operations: number[]): Promise<void> {
      if (isTauri) await commands.undoActions(operations);
      else await mockMail.undo(operations);
    },
    async snooze(threads: number[], until: number): Promise<void> {
      if (isTauri) await commands.snoozeThreads(threads, until);
      else await mockMail.snooze(threads, until);
    },
    async unsnooze(threads: number[]): Promise<void> {
      if (isTauri) await commands.unsnoozeThreads(threads);
      else await mockMail.unsnooze(threads);
    },
    async snoozed(): Promise<Thread_Serialize[]> {
      return isTauri ? commands.listSnoozed() : mockMail.snoozed();
    },
    async labels(threads: number[]): Promise<LabelUse[]> {
      return isTauri ? commands.labelsOfThreads(threads) : mockMail.labelsOf(threads);
    },
  },

  compose: {
    /** `when` is the date of the original, as the quoted text shows it. */
    async create(
      mode: DraftMode,
      source: number | null,
      account: number | null,
      to: Address_Serialize[],
      when: string,
    ): Promise<Draft_Serialize> {
      return isTauri
        ? commands.createDraft(mode, source, account, to, when)
        : mockCompose.create(mode, source, account, to, when);
    },
    async openMessage(message: number): Promise<Draft_Serialize> {
      return isTauri ? commands.openDraftMessage(message) : mockCompose.openMessage(message);
    },
    async get(id: number): Promise<Draft_Serialize> {
      return isTauri ? commands.getDraft(id) : mockCompose.get(id);
    },
    async list(): Promise<Draft_Serialize[]> {
      return isTauri ? commands.listDrafts() : mockCompose.list();
    },
    async save(draft: DraftInput_Serialize): Promise<void> {
      if (isTauri) await commands.saveDraft(draft);
      else await mockCompose.save(draft);
    },
    async discard(id: number): Promise<void> {
      if (isTauri) await commands.discardDraft(id);
      else await mockCompose.discard(id);
    },
    /** Returns when the message leaves (milliseconds). */
    async send(id: number, at: number | null): Promise<number> {
      return isTauri ? commands.sendDraft(id, at) : mockCompose.send(id, at);
    },
    /** False if the message has already left. */
    async cancelSend(id: number): Promise<boolean> {
      return isTauri ? commands.cancelSend(id) : mockCompose.cancelSend(id);
    },
    async addFile(filename: string, mime: string, data: string): Promise<DraftFile_Serialize> {
      return isTauri
        ? commands.addDraftFile(filename, mime, data)
        : mockCompose.addFile(filename, mime, data);
    },
    async suggest(text: string): Promise<Address_Serialize[]> {
      return isTauri ? commands.suggestAddresses(text) : mockCompose.suggest(text);
    },
    async signatures(): Promise<Signature[]> {
      return isTauri ? commands.listSignatures() : mockCompose.signatures();
    },
    async saveSignature(signature: Signature): Promise<number> {
      return isTauri ? commands.saveSignature(signature) : mockCompose.saveSignature(signature);
    },
    async deleteSignature(id: number): Promise<void> {
      if (isTauri) await commands.deleteSignature(id);
      else await mockCompose.deleteSignature(id);
    },
    async setAccountSignatures(
      account: number,
      forNew: number | null,
      forReply: number | null,
    ): Promise<void> {
      if (isTauri) await commands.setAccountSignatures(account, forNew, forReply);
      else await mockMail.setAccountSignatures(account, forNew, forReply);
    },
    async templates(): Promise<Template_Serialize[]> {
      return isTauri ? commands.listTemplates() : mockCompose.templates();
    },
    async saveTemplate(template: Template_Serialize): Promise<number> {
      return isTauri ? commands.saveTemplate(template) : mockCompose.saveTemplate(template);
    },
    async deleteTemplate(id: number): Promise<void> {
      if (isTauri) await commands.deleteTemplate(id);
      else await mockCompose.deleteTemplate(id);
    },
    async templateUsed(id: number): Promise<void> {
      if (isTauri) await commands.templateUsed(id);
    },
  },

  calendar: {
    async list(): Promise<Calendar_Serialize[]> {
      return isTauri ? commands.listCalendars() : mockCalendar.list();
    },
    async set(id: number, visible: boolean, color: string | null): Promise<void> {
      if (isTauri) await commands.setCalendar(id, visible, color);
      else mockCalendar.set(id, visible, color);
    },
    /** Days without a time are in UTC: ask for a day more on each side. */
    async events(from: number, to: number): Promise<Occurrence_Serialize[]> {
      return isTauri ? commands.listEvents(from, to) : mockCalendar.events(from, to);
    },
    async search(text: string): Promise<Occurrence_Serialize[]> {
      return isTauri ? commands.searchEvents(text) : mockCalendar.search(text);
    },
    async event(id: number, at: number | null): Promise<EventDetail_Serialize> {
      return isTauri ? commands.getEvent(id, at) : mockCalendar.event(id, at);
    },
    async create(calendar: number, fields: EventFields_Serialize): Promise<number> {
      return isTauri
        ? commands.createEvent(calendar, fields)
        : mockCalendar.create(calendar, fields);
    },
    async update(
      id: number,
      at: number | null,
      scope: Scope,
      fields: EventFields_Serialize,
      calendar: number,
    ): Promise<number> {
      return isTauri
        ? commands.updateEvent(id, at, scope, fields, calendar)
        : mockCalendar.update(id, at, scope, fields, calendar);
    },
    async remove(id: number, at: number | null, scope: Scope): Promise<void> {
      if (isTauri) await commands.deleteEvent(id, at, scope);
      else mockCalendar.remove(id, at, scope);
    },
    async respond(id: number, at: number | null, scope: Scope, answer: Answer): Promise<void> {
      if (isTauri) await commands.respondEvent(id, at, scope, answer);
      else mockCalendar.respond(id, answer);
    },
    async invite(message: number): Promise<Invite_Serialize | null> {
      return isTauri ? commands.messageInvite(message) : mockCalendar.invite(message);
    },
    /** `calendar` is where to keep the event if the account has none that receives it. */
    async respondInvite(message: number, answer: Answer, calendar: number | null): Promise<void> {
      if (isTauri) await commands.respondInvite(message, answer, calendar);
      else mockCalendar.respondInvite(message, answer);
    },
    async addInvite(message: number, calendar: number): Promise<void> {
      if (isTauri) await commands.addInvite(message, calendar);
      else mockCalendar.addInvite(message, calendar);
    },
    async status(): Promise<PimStatus_Serialize[]> {
      return isTauri ? commands.pimStatus() : [];
    },
    async syncNow(): Promise<void> {
      if (isTauri) await commands.pimSyncNow();
    },
    async servers(account: number): Promise<DavServers> {
      return isTauri ? commands.davServers(account) : { calendars: "", contacts: "" };
    },
    async saveServers(account: number, servers: DavServers): Promise<void> {
      if (isTauri) await commands.saveDavServers(account, servers);
    },
  },

  contacts: {
    async books(): Promise<AddressBook[]> {
      return isTauri ? commands.listAddressBooks() : mockContacts.books();
    },
    async list(): Promise<Contact_Serialize[]> {
      return isTauri ? commands.listContacts() : mockContacts.list();
    },
    async save(id: number | null, book: number, fields: ContactFields_Serialize): Promise<number> {
      return isTauri ? commands.saveContact(id, book, fields) : mockContacts.save(id, book, fields);
    },
    async remove(id: number): Promise<void> {
      if (isTauri) await commands.deleteContact(id);
      else mockContacts.remove(id);
    },
  },

  /** The computer, the data folder, the settings as a file. */
  system: {
    async status(): Promise<SystemStatus_Serialize> {
      return isTauri ? commands.systemStatus() : { ...mockSystem };
    },
    async setAutostart(on: boolean): Promise<void> {
      if (isTauri) await commands.setAutostart(on);
      else mockSystem.autostart = on;
    },
    async becomeMailApp(): Promise<void> {
      if (isTauri) await commands.becomeMailApp();
      else mockSystem.mailApp = true;
    },
    async openDataFolder(): Promise<void> {
      if (isTauri) await commands.openDataFolder();
    },
    async clearCache(): Promise<void> {
      if (isTauri) await commands.clearCache();
    },
    async rebuildIndex(): Promise<number> {
      return isTauri ? commands.rebuildSearchIndex() : 213;
    },
    /** False if the user gave up. */
    async exportSettings(): Promise<boolean> {
      return isTauri ? commands.exportSettings() : true;
    },
    async importSettings(): Promise<ImportedSettings | null> {
      return isTauri ? commands.importSettings() : { signatures: 1, templates: 2, rules: 0 };
    },
    async tryNotification(): Promise<void> {
      if (isTauri) await commands.tryNotification();
    },
  },

  ai: {
    async status(): Promise<AiStatus_Serialize> {
      return isTauri ? commands.aiStatus() : mockAi.status((await api.getSettings()).ai.relay);
    },
    async prepare(): Promise<void> {
      if (isTauri) await commands.prepareAi();
    },
    async summarize(message: number): Promise<string> {
      return isTauri ? commands.summarizeMessage(message) : mockAi.summarize();
    },
    async write(a: {
      draft: number;
      task: AiTask;
      wish: string;
      /** What the user wrote so far. */
      text: string;
      /** Who signs, when there is no signature. */
      name: string | null;
    }): Promise<AiDraft_Serialize> {
      return isTauri
        ? commands.writeWithAi(a.draft, a.task, a.wish, a.text, a.name)
        : mockAi.write(a.task, a.wish, a.text);
    },
    /** A question from beginning to end, to see what does not work. */
    async check(): Promise<AiCheck_Serialize> {
      return isTauri ? commands.checkAi() : mockAi.check();
    },
    async translate(message: number): Promise<string> {
      return isTauri ? commands.translateMessage(message) : mockAi.translate();
    },
    async replies(message: number, name: string | null): Promise<QuickReply[]> {
      return isTauri ? commands.quickReplies(message, name) : mockAi.replies();
    },
    async events(message: number): Promise<MailFindings_Serialize> {
      return isTauri ? commands.messageEvents(message) : mockAi.events(message);
    },
    async findEvents(message: number): Promise<MailFindings_Serialize> {
      return isTauri ? commands.findEvents(message) : mockAi.findEvents(message);
    },
    async addEvent(
      message: number,
      which: number,
      calendar: number | null,
    ): Promise<Found_Serialize> {
      return isTauri
        ? commands.addFoundEvent(message, which, calendar)
        : mockAi.addEvent(message, which);
    },
    /** Put away, done, or back as it was. */
    async markFound(message: number, which: number, state: FoundState): Promise<void> {
      if (isTauri) await commands.markFoundEvent(message, which, state);
      else mockAi.markFound(message, which, state);
    },
    async changeKind(message: number, which: number, kind: FoundKind): Promise<Found_Serialize> {
      return isTauri
        ? commands.changeFoundKind(message, which, kind)
        : mockAi.changeKind(message, which, kind);
    },
    async kinds(): Promise<FoundCounts_Serialize> {
      return isTauri ? commands.foundKinds() : mockAi.kinds();
    },
    /** A search written by the AI out of the user's words. */
    async search(wish: string): Promise<AiSearch_Serialize> {
      return isTauri ? commands.searchWithAi(wish) : mockAi.search(wish);
    },
    async phoneModels(): Promise<PhoneModel_Serialize[]> {
      return isTauri ? commands.phoneModels() : mockAi.phoneModels();
    },
    /** How the first reading of all the mail goes. */
    async progress(): Promise<AiProgress_Serialize> {
      return isTauri ? commands.aiProgress() : mockAi.progress();
    },
    /** The computers a phone could ask. */
    async computers(): Promise<AiComputer_Serialize[]> {
      return isTauri ? commands.aiComputers() : mockAi.computers();
    },
    async eventFields(message: number, which: number): Promise<EventFields_Serialize> {
      return isTauri
        ? commands.foundEventFields(message, which)
        : mockAi.eventFields(message, which);
    },
    async brief(): Promise<Brief_Serialize | null> {
      return isTauri ? commands.dayBrief() : mockAi.brief();
    },
    async command(command: Command): Promise<Report_Serialize> {
      return isTauri ? commands.askAssistant(command) : mockAi.command(command);
    },
    async start(steps: number[]): Promise<Step_Serialize[]> {
      return isTauri ? commands.startAssistant(steps) : mockAi.start(steps);
    },
    async stop(): Promise<void> {
      if (isTauri) await commands.stopAssistant();
      else mockAi.stop();
    },
  },
  /** Only on a phone. */
  phone: {
    async status(): Promise<PhoneStatus | null> {
      if (isTauri) return commands.phoneStatus();
      // The preview in a browser pretends to have a clock on top and a gesture bar below.
      return isPhone ? { ...mockPhone } : null;
    },
    async ask(what: PhoneRequest): Promise<void> {
      if (isTauri) await commands.askPhone(what);
      else if (what === "notifications") mockPhone.notifications = true;
      else if (what === "unrestricted") mockPhone.unrestricted = true;
    },
    async setAlwaysOn(on: boolean): Promise<void> {
      if (isTauri) await commands.setAlwaysOn(on);
      else mockPhone.alwaysOn = on;
    },
    async shareText(text: string): Promise<void> {
      if (isTauri) await commands.shareText(text);
    },
    async setNoticeStyle(style: NoticeStyle): Promise<void> {
      if (isTauri) await commands.setNoticeStyle(style);
      else mockPhone.noticeStyle = style;
    },
    async setCheckEvery(minutes: number): Promise<void> {
      if (isTauri) await commands.setCheckEvery(minutes);
      else mockPhone.every = minutes;
    },
    async handOver(id: number, share: boolean, force = false): Promise<SaveOutcome> {
      if (isTauri) return commands.handOverAttachment(id, share, force);
      return { outcome: "cancelled" };
    },
    async view(path: string): Promise<void> {
      if (isTauri) await commands.viewSaved(path);
    },
    async takeShared(path: string, name: string, mime: string): Promise<DraftFile_Serialize> {
      return commands.takeSharedFile(path, name, mime);
    },
  },

  agents: {
    async server(): Promise<ServerStatus_Serialize> {
      return isTauri ? commands.agentServer() : mockAgents.server();
    },
    async profiles(): Promise<AgentProfile_Serialize[]> {
      return isTauri ? commands.listAgentProfiles() : mockAgents.profiles();
    },
    /** The only time the token is seen. */
    async create(settings: ProfileSettings): Promise<FreshToken> {
      return isTauri ? commands.createAgentProfile(settings) : mockAgents.create(settings);
    },
    async save(id: number, settings: ProfileSettings): Promise<void> {
      if (isTauri) await commands.saveAgentProfile(id, settings);
      else mockAgents.save(id, settings);
    },
    async rotate(id: number): Promise<FreshToken> {
      return isTauri ? commands.rotateAgentToken(id) : mockAgents.rotate(id);
    },
    async revoke(id: number): Promise<void> {
      if (isTauri) await commands.revokeAgentProfile(id);
      else mockAgents.revoke(id);
    },
    async suspend(id: number, suspended: boolean): Promise<void> {
      if (isTauri) await commands.setAgentSuspended(id, suspended);
      else mockAgents.suspend(id, suspended);
    },
    async stop(): Promise<void> {
      if (isTauri) await commands.stopAgents();
      else mockAgents.stop();
    },
    async approvals(): Promise<Approval_Serialize[]> {
      return isTauri ? commands.listApprovals() : mockAgents.approvals();
    },
    /** False if the agent no longer waits. */
    async decide(id: number, approved: boolean): Promise<boolean> {
      return isTauri ? commands.decideApproval(id, approved) : mockAgents.decide(id);
    },
    async activity(filter: ActivityFilter_Serialize): Promise<AgentCall_Serialize[]> {
      return isTauri ? commands.agentActivity(filter) : mockAgents.activity(filter);
    },
    async undo(id: number): Promise<boolean> {
      return isTauri ? commands.undoAgentCall(id) : mockAgents.undo(id);
    },
    async clients(): Promise<ClientStatus_Serialize[]> {
      return isTauri ? commands.agentClients() : mockAgents.clients();
    },
    /** Writes Flymail in the configuration of a program. */
    async link(client: AgentClient, profile: number): Promise<void> {
      if (isTauri) await commands.linkAgentClient(client, profile);
      else mockAgents.link(client, profile);
    },
    async restartClaude(): Promise<void> {
      if (isTauri) await commands.restartClaudeDesktop();
      else await mockAgents.restartClaude();
    },
    /** Tries the connection as the program would. */
    async check(client: AgentClient): Promise<LinkCheck> {
      if (isTauri) return commands.checkAgentClient(client);
      return { tools: 42, accounts: 3 };
    },
  },

  accounts: {
    async googleClient(): Promise<GoogleClientInfo_Serialize> {
      if (isTauri) return commands.googleClientInfo();
      return {
        saved: localStorage.getItem(MOCK_GOOGLE) !== null,
        clientId: localStorage.getItem(MOCK_GOOGLE),
      };
    },
    async saveGoogleClient(
      clientId: string,
      clientSecret: string,
    ): Promise<GoogleClientInfo_Serialize> {
      if (isTauri) return commands.saveGoogleClient(clientId, clientSecret);
      if (!clientId.trim().endsWith(".apps.googleusercontent.com"))
        throw mockError("googleBadClient");
      localStorage.setItem(MOCK_GOOGLE, clientId.trim());
      return { saved: true, clientId: clientId.trim() };
    },
    async connectGoogle(
      account: number | null,
      label: string,
      color: string,
      /** `null` keeps what the account uses now. */
      services: Services | null,
    ): Promise<Account_Serialize> {
      if (isTauri) return commands.connectGoogle(account, label, color, services);
      await new Promise((r) => setTimeout(r, 1200));
      const accounts = await mockMail.listAccounts();
      return { ...accounts[0]!, ...(services && { services }) };
    },
    async cancelGoogle(): Promise<void> {
      if (isTauri) await commands.cancelGoogleAuth();
    },
    async update(
      id: number,
      label: string,
      color: string,
      icon: string,
    ): Promise<Account_Serialize> {
      if (isTauri) return commands.updateAccount(id, label, color, icon);
      return mockMail.updateAccount(id, { label, color, icon });
    },
    /** `data` is the picture in base64. */
    async setPhoto(id: number, data: string): Promise<Account_Serialize> {
      if (isTauri) return commands.setAccountPhoto(id, data);
      return mockMail.updateAccount(id, { icon: "photo", photo: `data:image/*;base64,${data}` });
    },
    async setServices(id: number, services: Services): Promise<Account_Serialize> {
      if (isTauri) return commands.setAccountServices(id, services);
      return mockMail.updateAccount(id, { services });
    },
    async order(ids: number[]): Promise<void> {
      if (isTauri) await commands.orderAccounts(ids);
      else await mockMail.orderAccounts(ids);
    },
    async remove(id: number): Promise<void> {
      if (isTauri) await commands.removeAccount(id);
    },
  },

  devices: {
    async status(): Promise<DeviceStatus_Serialize> {
      return isTauri ? commands.deviceStatus() : mockDevices.status();
    },
    /** Whether other devices already share their data through this account. */
    async inAccount(account: number): Promise<boolean> {
      return isTauri ? commands.devicesInAccount(account) : false;
    },
    async start(account: number): Promise<void> {
      if (isTauri) await commands.startDeviceSync(account);
      else mockDevices.start(account);
    },
    async join(code: string): Promise<void> {
      if (isTauri) await commands.joinDeviceSync(code);
      else mockDevices.join(code);
    },
    /** `everything` empties the shared data too. */
    async stop(everything: boolean): Promise<void> {
      if (isTauri) await commands.stopDeviceSync(everything);
      else mockDevices.stop();
    },
    async now(): Promise<void> {
      if (isTauri) await commands.syncDevicesNow();
      else mockDevices.now();
    },
    async code(): Promise<string> {
      return isTauri ? commands.deviceCode() : mockDevices.code();
    },
    /** What a phone reads to join: shown only when asked for. */
    async pairingCode(): Promise<QrCode> {
      return isTauri ? commands.pairingCode() : mockDevices.pairingCode();
    },
    /** On a phone: reads that code with the camera. `null` if the user gave up. */
    async scan(): Promise<Scanned_Serialize | null> {
      return isTauri ? commands.scanPairing() : mockDevices.scan();
    },
    /** Joins the devices of the code read before; false if there is nothing to finish. */
    async finishPairing(): Promise<boolean> {
      return isTauri ? commands.finishPairing() : false;
    },
    async renew(): Promise<void> {
      if (isTauri) await commands.renewDeviceCode();
      else mockDevices.renew();
    },
    async rename(name: string): Promise<void> {
      if (isTauri) await commands.renameDevice(name);
      else mockDevices.rename(name);
    },
    async dismiss(id: string): Promise<void> {
      if (isTauri) await commands.dismissDevice(id);
      else mockDevices.dismiss(id);
    },
    /** Accounts of the other devices that are not here. */
    async elsewhere(): Promise<AccountElsewhere_Serialize[]> {
      return isTauri ? commands.accountsElsewhere() : mockDevices.elsewhere();
    },
    async hide(key: string): Promise<void> {
      if (isTauri) await commands.hideAccountElsewhere(key);
      else mockDevices.hide(key);
    },
  },

  servers: {
    async discover(address: string): Promise<Discovered_Serialize> {
      return isTauri ? commands.discoverServers(address) : mockServers.discover(address);
    },
    async connect(input: MailServerInput_Serialize): Promise<ConnectOutcome_Serialize> {
      return isTauri ? commands.connectMailServer(input) : mockServers.connect(input);
    },
    async of(account: number): Promise<AccountServers_Serialize> {
      return isTauri ? commands.accountServers(account) : mockServers.of(account);
    },
    async probe(
      server: ServerConfig_Serialize,
      protocol: Protocol,
    ): Promise<ProbeResult_Serialize> {
      return isTauri ? commands.probeServer(server, protocol) : mockServers.probe(server);
    },
    async acceptKey(account: number, protocol: Protocol, key: string): Promise<void> {
      if (isTauri) await commands.acceptServerKey(account, protocol, key);
    },
  },

  async frontendReady(): Promise<void> {
    if (isTauri) await commands.frontendReady(isEvalBlocked());
  },
};

/**
 * True when the CSP stops dynamic code evaluation. The smoke test fails if it does not,
 * proving in the real WebView that `script-src` has no `unsafe-eval` (docs/ROADMAP.md, phase 1).
 */
export function isEvalBlocked(): boolean {
  try {
    // eslint-disable-next-line no-new-func -- deliberate probe: this must throw under our CSP
    new Function("return 1")();
    return false;
  } catch {
    return true;
  }
}

/** URL of something served by one of the backend's protocols (`src-tauri/src/protocols.rs`). */
export function protocolUrl(scheme: "flymail-att" | "flymail-avatar", path: string): string {
  // WebView2 and Android map custom schemes to http://<scheme>.localhost/.
  const mapped = isPhone || (typeof navigator !== "undefined" && /Win/.test(navigator.platform));
  return mapped ? `http://${scheme}.localhost/${path}` : `${scheme}://localhost/${path}`;
}

/** Opens a web page in the user's browser (the WebView itself never navigates away). */
export function openExternal(url: string): void {
  if (isTauri) void openUrl(url);
  else window.open(url, "_blank", "noopener,noreferrer");
}
