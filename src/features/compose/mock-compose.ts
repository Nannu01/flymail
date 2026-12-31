/** In-memory drafts, signatures and templates for the browser preview and the tests. */
import type {
  Address_Serialize,
  DraftFile_Serialize,
  DraftInput_Serialize,
  DraftMode,
  Draft_Serialize,
  Signature,
  Template_Serialize,
} from "@/lib/bindings";
import { mockMail } from "@/features/mail/mock-backend";

const drafts = new Map<number, Draft_Serialize>();
const timers = new Map<number, ReturnType<typeof setTimeout>>();
let nextId = 1;

let signatures: Signature[] = [
  {
    id: 1,
    name: "Personale",
    bodyHtml: "<p>--</p><p><strong>Niccolò</strong></p>",
    aboveQuote: false,
  },
  {
    id: 2,
    name: "Università",
    bodyHtml: "<p>--</p><p>Niccolò, Ingegneria informatica</p>",
    aboveQuote: true,
  },
];
let templates: Template_Serialize[] = [
  {
    id: 1,
    name: "Richiesta di ricevimento",
    subject: "Richiesta di ricevimento",
    bodyHtml:
      "<p>Gentile {{nome}},</p><p></p><p>le scrivo per chiederle un ricevimento su {{corso}}.</p><p></p><p>Cordiali saluti,</p><p>{{mio_nome}}</p>",
    attachments: [
      {
        key: "mock-template",
        attachmentId: null,
        filename: "Domande.pdf",
        mime: "application/pdf",
        size: 84_000,
      },
    ],
    accountId: null,
  },
];
const notFound = () => Object.assign(new Error("not found"), { kind: "notFound" });

export const mockCompose = {
  async create(
    mode: DraftMode,
    source: number | null,
    account: number | null,
    to: Address_Serialize[],
    when: string,
  ): Promise<Draft_Serialize> {
    const accounts = await mockMail.listAccounts();
    const thread = source === null ? null : await mockMail.getThread(Math.floor(source / 100));
    const m = thread?.messages.find((x) => x.id === source) ?? null;
    const from = accounts.find((a) => a.id === (account ?? m?.accountId)) ?? accounts[0]!;
    const reply = mode === "reply" || mode === "replyAll";
    const signatureId = mode === "new" ? from.signatureNew : from.signatureReply;
    const signature = signatures.find((s) => s.id === signatureId);
    const draft: Draft_Serialize = {
      id: nextId++,
      accountId: from.id,
      mode,
      to: reply && m?.from ? [m.from] : to,
      cc: mode === "replyAll" && m ? m.cc.filter((a) => a.email !== from.email) : [],
      bcc: [],
      subject: m ? `${reply ? "Re:" : "Fwd:"} ${m.subject}` : "",
      bodyHtml: `<p></p>${signature ? `<div data-signature="${signature.id}">${signature.bodyHtml}</div>` : ""}`,
      quoteHtml: m
        ? `<div>Il ${when} ${m.from?.name ?? ""} ha scritto:</div><blockquote style="margin:0 0 0 0.8ex;border-left:1px solid #ccc;padding-left:1ex">${m.snippet}</blockquote>`
        : "",
      attachments: [],
      signatureId: signatureId ?? null,
      followUpDays: null,
      state: "editing",
      sendAt: null,
      updatedAt: Date.now(),
      lastError: null,
      synced: false,
    };
    drafts.set(draft.id, draft);
    return { ...draft };
  },

  async openMessage(message: number): Promise<Draft_Serialize> {
    return mockCompose.create("new", message, null, [], "");
  },

  async get(id: number): Promise<Draft_Serialize> {
    const d = drafts.get(id);
    if (!d) throw notFound();
    return { ...d };
  },

  async list(): Promise<Draft_Serialize[]> {
    return [...drafts.values()].map((d) => ({ ...d, bodyHtml: "", quoteHtml: "" }));
  },

  async save({ keepQuote, ...draft }: DraftInput_Serialize): Promise<void> {
    const old = drafts.get(draft.id);
    if (!old) throw notFound();
    drafts.set(draft.id, {
      ...old,
      ...draft,
      quoteHtml: keepQuote ? old.quoteHtml : "",
      updatedAt: Date.now(),
    });
  },

  async discard(id: number): Promise<void> {
    drafts.delete(id);
  },

  async send(id: number, at: number | null): Promise<number> {
    const d = drafts.get(id);
    if (!d) throw notFound();
    const when = Math.max(at ?? 0, Date.now() + 10_000);
    drafts.set(id, { ...d, state: "queued", sendAt: when });
    timers.set(
      id,
      setTimeout(() => drafts.delete(id), Math.min(when - Date.now(), 2 ** 31 - 1)),
    );
    return when;
  },

  async cancelSend(id: number): Promise<boolean> {
    const d = drafts.get(id);
    if (!d) return false;
    clearTimeout(timers.get(id));
    drafts.set(id, { ...d, state: "editing", sendAt: null });
    return true;
  },

  async addFile(filename: string, mime: string, data: string): Promise<DraftFile_Serialize> {
    return {
      key: `mock-${nextId++}`,
      attachmentId: null,
      filename,
      mime,
      size: Math.floor((data.length * 3) / 4),
    };
  },

  async suggest(text: string): Promise<Address_Serialize[]> {
    const page = await mockMail.searchMail(text, null, 40);
    const seen = new Map<string, Address_Serialize>();
    for (const t of page.threads) {
      for (const p of t.participants) {
        if (`${p.name ?? ""} ${p.email}`.toLowerCase().includes(text.toLowerCase()))
          seen.set(p.email, p);
      }
    }
    return [...seen.values()].slice(0, 8);
  },

  async signatures(): Promise<Signature[]> {
    return signatures;
  },

  async saveSignature(s: Signature): Promise<number> {
    const id = s.id || nextId++;
    signatures = s.id
      ? signatures.map((x) => (x.id === id ? s : x))
      : [...signatures, { ...s, id }];
    return id;
  },

  async deleteSignature(id: number): Promise<void> {
    signatures = signatures.filter((s) => s.id !== id);
  },

  async templates(): Promise<Template_Serialize[]> {
    return templates;
  },

  async saveTemplate(t: Template_Serialize): Promise<number> {
    const id = t.id || nextId++;
    templates = t.id ? templates.map((x) => (x.id === id ? t : x)) : [...templates, { ...t, id }];
    return id;
  },

  async deleteTemplate(id: number): Promise<void> {
    templates = templates.filter((t) => t.id !== id);
  },
};
