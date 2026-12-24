/**
 * Bridge to the Rust backend. Inside Tauri it calls the generated commands; in a plain
 * browser (Vite preview, unit tests) it falls back to an in-memory mock so the UI still runs.
 */
import { Channel } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";

import { mockCompose } from "@/features/compose/mock-compose";
import { mockServers } from "@/features/accounts/mock-servers";
import { mockMail } from "@/features/mail/mock-backend";
import {
  commands,
  type Account_Serialize,
  type AccountServers_Serialize,
  type ConnectOutcome_Serialize,
  type Discovered_Serialize,
  type MailServerInput_Serialize,
  type ProbeResult_Serialize,
  type Protocol,
  type ServerConfig_Serialize,
  type Address_Serialize,
  type AppInfo,
  type CommandError,
  type InstallProgress_Deserialize,
  type InstallProgress_Serialize,
  type Settings_Serialize,
  type UpdateCheck_Serialize,
  type Category,
  type CategoryCount,
  type CategoryRule,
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
  type ThreadDetail_Serialize,
  type ThreadListQuery_Deserialize,
  type UpdateInfo_Serialize,
} from "@/lib/bindings";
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
    async saveAttachment(id: number, force = false): Promise<SaveOutcome> {
      if (!isTauri) return { outcome: "cancelled" };
      return commands.saveAttachment(id, force);
    },
    async setThreadCategory(
      thread: number,
      category: Category,
      scope: CategoryScope,
    ): Promise<number> {
      if (isTauri) return commands.setThreadCategory(thread, category, scope);
      return mockMail.setThreadCategory(thread, category, scope);
    },
    async categoryRules(): Promise<CategoryRule[]> {
      return isTauri ? commands.listCategoryRules() : mockMail.listCategoryRules();
    },
    async deleteCategoryRule(id: number): Promise<void> {
      if (isTauri) await commands.deleteCategoryRule(id);
      else await mockMail.deleteCategoryRule(id);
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
    ): Promise<Account_Serialize> {
      if (isTauri) return commands.connectGoogle(account, label, color);
      await new Promise((r) => setTimeout(r, 1200));
      const accounts = await mockMail.listAccounts();
      return accounts[0]!;
    },
    async cancelGoogle(): Promise<void> {
      if (isTauri) await commands.cancelGoogleAuth();
    },
    async update(id: number, label: string, color: string): Promise<Account_Serialize> {
      if (isTauri) return commands.updateAccount(id, label, color);
      return mockMail.updateAccount(id, label, color);
    },
    async remove(id: number): Promise<void> {
      if (isTauri) await commands.removeAccount(id);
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
  // WebView2 maps custom schemes to http://<scheme>.localhost/.
  const windows = typeof navigator !== "undefined" && /Win/.test(navigator.platform);
  return windows ? `http://${scheme}.localhost/${path}` : `${scheme}://localhost/${path}`;
}

/** Opens a web page in the user's browser (the WebView itself never navigates away). */
export function openExternal(url: string): void {
  if (isTauri) void openUrl(url);
  else window.open(url, "_blank", "noopener,noreferrer");
}
