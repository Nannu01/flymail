/** One message being written (docs/UI_SPEC.md §8). It stays mounted while it is a pill, so
 * nothing gets lost by putting it aside. */
import type { Editor } from "@tiptap/core";
import { DOMParser } from "@tiptap/pm/model";
import { useQueryClient } from "@tanstack/react-query";
import {
  LayoutTemplate,
  Maximize2,
  Minimize2,
  Minus,
  MoreHorizontal,
  Send,
  Signature as SignatureIcon,
  Trash2,
  X,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { toast } from "sonner";

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Separator } from "@/components/ui/separator";
import { asParagraphs, useAi } from "@/features/ai/data";
import { AiPill } from "@/features/ai/spark";
import { Writer } from "@/features/ai/writer";
import { useMailAccounts } from "@/features/mail/data";
import { MessageFrame } from "@/features/mail/message-frame";
import { TONE } from "@/features/mail/tones";
import type {
  AiDraft_Serialize as AiDraft,
  AiTask,
  CommandError,
  DraftFile_Serialize,
  DraftInput_Serialize,
  Signature,
  Template_Serialize,
} from "@/lib/bindings";
import { accountColorCss } from "@/lib/colors";
import { isPhone } from "@/lib/platform";
import { useSettings } from "@/lib/settings";
import { displayKeys, keyOf, keysFor, type ShortcutId } from "@/lib/shortcuts";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { outsiders, parseAddresses } from "./addresses";
import { composeKeys, refreshDrafts, useSignatures, useTemplates } from "./data";
import { attach, totalSize } from "./attach";
import { FileChips } from "./files";
import { RecipientsField } from "./recipients";
import { EditorToolbar, RichEditor, type SlashItem } from "./rich-editor";
import {
  cancelSend,
  closers,
  composeError,
  useCompose,
  type ComposeWindow,
  type Draft,
} from "./store";
import { fill, mentionsAttachment, unresolved, variablesFor } from "./templates";
import { Attach, FollowUp, SendLater, SignaturePicker, Templates } from "./tools";
import { TOOL, useTools } from "./use-tools";

const SAVE_AFTER = 700;

type Form = DraftInput_Serialize;

const formOf = (d: Draft): Form => ({
  id: d.id,
  accountId: d.accountId,
  to: d.to,
  cc: d.cc,
  bcc: d.bcc,
  subject: d.subject,
  bodyHtml: d.bodyHtml,
  keepQuote: d.quoteHtml !== "",
  attachments: d.attachments,
  signatureId: d.signatureId,
  followUpDays: d.followUpDays,
});

const time = new Intl.DateTimeFormat("it-IT", {
  weekday: "long",
  day: "numeric",
  month: "long",
  hour: "2-digit",
  minute: "2-digit",
});

/** The signature block in the text, if there is one. */
function findSignature(editor: Editor) {
  let found: { pos: number; size: number; text: string } | null = null;
  editor.state.doc.descendants((node, pos) => {
    if (node.type.name !== "signature") return found === null;
    found ??= { pos, size: node.nodeSize, text: JSON.stringify(node.content.toJSON()) };
    return false;
  });
  return found as { pos: number; size: number; text: string } | null;
}

const signatureHtml = (s: Signature) => `<div data-signature="${s.id}">${s.bodyHtml}</div>`;

function replaceSignature(editor: Editor, next: Signature | undefined) {
  const old = findSignature(editor);
  const chain = editor.chain();
  if (old) chain.deleteRange({ from: old.pos, to: old.pos + old.size });
  if (next)
    chain.insertContentAt(old?.pos ?? editor.state.doc.content.size, signatureHtml(next), {
      updateSelection: false,
    });
  chain.run();
}

export function Composer({ window: w }: { window: ComposeWindow }) {
  const client = useQueryClient();
  const settings = useSettings();
  const { accounts } = useMailAccounts();
  const signatures = useSignatures();
  const templates = useTemplates();
  const setView = useCompose((s) => s.setView);
  const closeWindow = useCompose((s) => s.close);
  const rename = useCompose((s) => s.rename);
  const revision = useCompose((s) => s.revision);
  const id = w.draft.id;

  // `latest` is the truth, updated at once; the state redraws the window.
  const [initial] = useState(() => formOf(w.draft));
  const latest = useRef(initial);
  const [form, setForm] = useState(initial);
  const [quote, setQuote] = useState(w.draft.quoteHtml);
  const [showCopies, setShowCopies] = useState(w.draft.cc.length + w.draft.bcc.length > 0);
  const [showQuote, setShowQuote] = useState(false);
  const [editor, setEditor] = useState<Editor | null>(null);
  const [saving, setSaving] = useState<"idle" | "saved" | "pending" | "failed">(
    w.fresh ? "idle" : "saved",
  );
  const [concerns, setConcerns] = useState<{ list: string[]; at: number | null } | null>(null);
  const tools = useTools();
  const [dropping, setDropping] = useState(false);
  const [busy, setBusy] = useState(false);
  const root = useRef<HTMLDivElement>(null);

  // ---- Saving
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const queue = useRef<Promise<boolean>>(Promise.resolve(true));
  /** What the backend has. */
  const stored = useRef(JSON.stringify(initial));
  const touched = useRef(!w.fresh);

  const flush = useCallback((): Promise<boolean> => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    queue.current = queue.current.then(async () => {
      const text = JSON.stringify(latest.current);
      if (text === stored.current) return true;
      try {
        await api.compose.save(latest.current);
        stored.current = text;
        if (!timer.current) setSaving("saved");
        return true;
      } catch {
        setSaving("failed");
        return false;
      }
    });
    return queue.current;
  }, []);

  const update = useCallback(
    (patch: Partial<Form>) => {
      latest.current = { ...latest.current, ...patch };
      setForm(latest.current);
      if (patch.subject !== undefined) rename(id, patch.subject);
      touched.current = true;
      setSaving("pending");
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(() => void flush(), SAVE_AFTER);
    },
    [flush, id, rename],
  );

  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );

  // A subject or text that came with the window (a `mailto:` link) is not saved yet.
  const [prefilled] = useState(
    w.fresh && (w.draft.subject !== "" || w.draft.cc.length > 0 || w.written),
  );
  useEffect(() => {
    if (!prefilled) return;
    stored.current = "";
    void flush();
  }, [prefilled, flush]);

  // Edited or sent elsewhere (Gmail's website, a phone).
  useEffect(() => {
    if (revision === 0) return;
    let stale = false;
    const before = stored.current;
    api.compose.get(id).then(
      (d) => {
        // What is being typed here wins over the news.
        if (stale || timer.current || stored.current !== before) return;
        if (d.state === "queued" || d.state === "sending") return;
        const next = formOf(d);
        const text = JSON.stringify(next);
        if (text === before) return;
        const bodyChanged = next.bodyHtml !== latest.current.bodyHtml;
        latest.current = next;
        stored.current = text;
        setForm(next);
        setQuote(d.quoteHtml);
        if (bodyChanged) editor?.commands.setContent(next.bodyHtml, { emitUpdate: false });
      },
      (e: unknown) => {
        if (stale || (e as CommandError).kind !== "notFound") return;
        closeWindow(id);
        toast("La bozza è stata inviata o eliminata altrove");
      },
    );
    return () => {
      stale = true;
    };
  }, [revision, id, editor, closeWindow]);

  // ---- Closing, discarding, sending
  const done = useCallback(() => {
    closeWindow(id);
    void refreshDrafts(client);
  }, [client, closeWindow, id]);

  /** What to do with the draft: asked by the × and by the bin. */
  const [asking, setAsking] = useState<"close" | "discard" | null>(null);

  /** Keeps the draft; `ask` lets the user choose first. One never touched has nothing to keep. */
  const close = async (ask = false) => {
    if (ask && touched.current) return setAsking("close");
    if (!touched.current) {
      done();
      await api.compose.discard(id).catch(() => undefined);
      void refreshDrafts(client);
      return;
    }
    if (await flush()) done();
    else toast.error("La bozza non è stata salvata: resta aperta");
  };

  // The pill has its own close button.
  useEffect(() => {
    closers.set(id, (ask) => void close(ask));
    return () => {
      closers.delete(id);
    };
  });

  const discard = async () => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    const empty = !touched.current;
    await queue.current;
    try {
      await api.compose.discard(id);
      done();
      if (!empty) toast("Bozza eliminata");
    } catch (e) {
      toast.error(composeError(e));
    }
  };

  const askToDiscard = () => (touched.current ? setAsking("discard") : void discard());

  const account = accounts.find((a) => a.id === form.accountId);

  const send = async (at: number | null, confirmed = false) => {
    if (busy) return;
    // An address still being typed becomes a recipient now.
    (document.activeElement as HTMLElement | null)?.blur();
    const left = [...(root.current?.querySelectorAll<HTMLInputElement>("[data-recipient]") ?? [])]
      .flatMap((field) => parseAddresses(field.value).invalid)
      .join(", ");
    if (left) {
      toast.error(`“${left}” non è un indirizzo valido`);
      return;
    }
    const f = latest.current;
    const everyone = [...f.to, ...f.cc, ...f.bcc];
    if (everyone.length === 0) {
      toast.error("Aggiungi almeno un destinatario");
      return;
    }
    const text = editor?.getText() ?? "";
    if (!confirmed) {
      const list: string[] = [];
      if (!f.subject.trim()) list.push("Il messaggio non ha un oggetto.");
      if (settings.compose.attachmentReminder && f.attachments.length === 0) {
        // The signature may talk about attachments in every message.
        const own = editor ? textWithoutSignature(editor) : text;
        if (mentionsAttachment(own)) list.push("Parli di un allegato, ma non ce ne sono.");
      }
      const missing = unresolved(`${f.subject} ${text}`);
      if (missing.length > 0) list.push(`Restano da compilare: ${missing.join(", ")}.`);
      if (settings.compose.externalWarning && w.draft.mode === "replyAll" && account) {
        const out = outsiders(account.email, everyone);
        if (out.length > 0)
          list.push(`Fuori dalla tua organizzazione: ${out.map((a) => a.email).join(", ")}.`);
      }
      if (list.length > 0) {
        setConcerns({ list, at });
        return;
      }
    }
    setBusy(true);
    if (!(await flush())) {
      setBusy(false);
      toast.error("La bozza non è stata salvata, quindi non è partita. Riprova.");
      return;
    }
    try {
      const when = await api.compose.send(id, at);
      done();
      const wait = when - Date.now();
      toast(at === null ? "Invio in corso…" : `Partirà ${time.format(when)}`, {
        duration: at === null ? Math.max(wait - 300, 1500) : 8000,
        action: { label: "Annulla", onClick: () => void cancelSend(id) },
      });
    } catch (e) {
      setBusy(false);
      toast.error(composeError(e));
    }
  };

  // ---- Signatures and templates
  const changeAccount = (accountId: number) => {
    const from = accounts.find((a) => a.id === latest.current.accountId);
    const to = accounts.find((a) => a.id === accountId);
    if (!to || from === to) return;
    const pick = (a: typeof to) => (w.draft.mode === "new" ? a.signatureNew : a.signatureReply);
    const current = signatures.find((s) => s.id === latest.current.signatureId);
    let signatureId = latest.current.signatureId;
    if (editor && (from ? signatureId === pick(from) : true)) {
      const block = findSignature(editor);
      const original = current && originalSignature(editor, current);
      // Only the account's own signature, and only if it was not edited by hand.
      if (block ? block.text === original : !current) {
        signatureId = pick(to);
        replaceSignature(
          editor,
          signatures.find((s) => s.id === signatureId),
        );
      }
    }
    update({ accountId, signatureId });
  };

  const chooseSignature = useCallback(
    (s: Signature | null) => {
      if (!editor) return;
      replaceSignature(editor, s ?? undefined);
      update({ signatureId: s?.id ?? null });
    },
    [editor, update],
  );

  const insertTemplate = useCallback(
    (t: Template_Serialize) => {
      if (!editor) return;
      const f = latest.current;
      const me = accounts.find((a) => a.id === f.accountId);
      const vars = variablesFor(f.to[0], me?.displayName ?? null);
      const patch: Partial<Form> = {};
      if (t.subject && !f.subject.trim()) patch.subject = fill(t.subject, vars, false);
      if (t.attachments.length > 0) {
        const have = new Set(f.attachments.map((a) => a.key));
        patch.attachments = [...f.attachments, ...t.attachments.filter((a) => !have.has(a.key))];
      }
      if (Object.keys(patch).length > 0) update(patch);
      editor
        .chain()
        .focus()
        .insertContent(fill(t.bodyHtml, vars, true))
        .run();
      void api.compose
        .templateUsed(t.id)
        .then(() => client.invalidateQueries({ queryKey: composeKeys.templates }));
    },
    [accounts, client, editor, update],
  );

  const saveAsTemplate = async () => {
    const f = latest.current;
    try {
      await api.compose.saveTemplate({
        id: 0,
        name: f.subject.trim() || "Nuovo modello",
        subject: f.subject,
        bodyHtml: editor ? htmlWithoutSignature(editor) : f.bodyHtml,
        attachments: f.attachments.filter((a) => a.attachmentId === null),
        accountId: null,
      });
      await client.invalidateQueries({ queryKey: composeKeys.templates });
      toast.success("Modello salvato", { description: "Lo trovi in Impostazioni → Modelli." });
    } catch (e) {
      toast.error(composeError(e));
    }
  };

  const slash = useMemo<SlashItem[]>(
    () => [
      ...templates.map((t) => ({
        label: t.name,
        hint: "Modello",
        icon: LayoutTemplate,
        run: () => insertTemplate(t),
      })),
      ...signatures.map((s) => ({
        label: s.name,
        hint: "Firma",
        icon: SignatureIcon,
        run: () => chooseSignature(s),
      })),
    ],
    [templates, signatures, insertTemplate, chooseSignature],
  );

  // ---- Help from the AI
  const ai = useAi();
  const [writing, setWriting] = useState(false);
  const askAi = async (task: AiTask, wish: string): Promise<AiDraft> => {
    // The subject is read from the draft.
    await flush();
    const signed = editor !== null && findSignature(editor) !== null;
    return api.ai.write({
      draft: id,
      task,
      wish,
      text: editor ? textBeforeSignature(editor) : "",
      name: signed ? null : (account?.displayName ?? null),
    });
  };
  const useProposal = ({ subject, text }: AiDraft) => {
    if (!editor) return;
    const block = findSignature(editor);
    const to = block ? block.pos : editor.state.doc.content.size;
    const before = latest.current.subject;
    if (subject && !before.trim()) update({ subject });
    editor
      .chain()
      .insertContentAt({ from: 0, to }, asParagraphs(text) + (block ? "<p></p>" : ""))
      .run();
    setWriting(false);
    toast("Testo inserito", {
      action: {
        label: "Annulla",
        onClick: () => {
          editor.commands.undo();
          if (latest.current.subject === subject) update({ subject: before });
        },
      },
    });
  };

  // ---- Files
  const fileInput = useRef<HTMLInputElement>(null);
  const addFiles = (files: File[]) => {
    void attach(files, totalSize(latest.current.attachments), (f) =>
      update({ attachments: [...latest.current.attachments, f] }),
    );
  };

  const removeFile = (f: DraftFile_Serialize) =>
    update({ attachments: latest.current.attachments.filter((x) => x !== f) });

  // ---- Keyboard
  const custom = settings.shortcuts.custom;
  /** With ⌘ or Ctrl these come before the editor's own keys (⌘Invio is a line break there);
   * the others after it, so Escape closes a menu first. */
  const onKeyDown = (e: React.KeyboardEvent, capture: boolean) => {
    // Keys of a menu or dialog opened from here arrive through React: they are not ours.
    if (!e.currentTarget.contains(e.target as Node) || e.defaultPrevented) return;
    const key = keyOf(e.nativeEvent);
    if (key === null || key.startsWith("mod+") !== capture) return;
    // Answering the AI must not send the message.
    if ((e.target as Element).closest("[data-ai-writer]")) return;
    const is = (a: ShortcutId) => keysFor(a, custom).includes(key);
    const run = is("send")
      ? () => void send(null)
      : is("fullScreen")
        ? () => setView(id, w.view === "full" ? "popup" : "full")
        : is("minimize")
          ? () => setView(id, "pill")
          : is("template")
            ? () => tools.set("templates", true)
            : is("discard")
              ? askToDiscard
              : is("closeCompose")
                ? () => void close()
                : null;
    if (!run) return;
    e.preventDefault();
    e.stopPropagation();
    run();
  };
  const hint = (a: ShortcutId) => {
    const k = keysFor(a, custom)[0];
    return k ? ` (${displayKeys(k)})` : "";
  };

  const reply = w.draft.mode === "reply" || w.draft.mode === "replyAll";
  const title =
    form.subject.trim() ||
    { new: "Nuovo messaggio", reply: "Risposta", replyAll: "Risposta a tutti", forward: "Inoltro" }[
      w.draft.mode
    ];
  const wide = w.view === "full" ? "mx-auto w-full max-w-[760px]" : "w-full";

  return (
    <div
      ref={root}
      className="relative flex h-full flex-col"
      onKeyDownCapture={(e) => onKeyDown(e, true)}
      onKeyDown={(e) => onKeyDown(e, false)}
      onDragOver={(e) => {
        if (!e.dataTransfer.types.includes("Files")) return;
        e.preventDefault();
        setDropping(true);
      }}
      onDragLeave={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDropping(false);
      }}
      onDropCapture={() => setDropping(false)}
      onDrop={(e) => {
        if (e.defaultPrevented || e.dataTransfer.files.length === 0) return;
        e.preventDefault();
        addFiles([...e.dataTransfer.files]);
      }}
    >
      <div
        data-compose-handle
        className="flex h-13 shrink-0 items-center gap-1 border-b pr-2 pl-4 select-none phone:h-14"
        onDoubleClick={(e) => {
          if (!isPhone && !(e.target as Element).closest("button"))
            setView(id, w.view === "full" ? "popup" : "full");
        }}
      >
        <div className="flex min-w-0 flex-1 items-center phone:flex-col phone:items-stretch">
          <span className="min-w-0 flex-1 truncate font-display text-xl font-bold tracking-tight phone:flex-none phone:leading-6">
            {title}
          </span>
          <span aria-live="polite" className="px-2 text-xs text-muted-foreground phone:px-0">
            {saving === "failed" ? (
              <button className="text-destructive hover:underline" onClick={() => void flush()}>
                Non salvata · Riprova
              </button>
            ) : (
              saving !== "idle" && (saving === "pending" ? "Salvataggio…" : "Bozza salvata")
            )}
          </span>
        </div>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label={`Riduci a pillola${hint("minimize")}`}
          title={`Riduci a pillola${hint("minimize")}`}
          onClick={() => setView(id, "pill")}
        >
          <Minus />
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          className="phone:hidden"
          aria-label={w.view === "full" ? "Riduci a finestra" : "Schermo intero"}
          title={`${w.view === "full" ? "Riduci a finestra" : "Schermo intero"}${hint("fullScreen")}`}
          onClick={() => setView(id, w.view === "full" ? "popup" : "full")}
        >
          {w.view === "full" ? <Minimize2 /> : <Maximize2 />}
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label="Chiudi"
          title="Chiudi"
          onClick={() => void close(true)}
        >
          <X />
        </Button>
      </div>

      <div className={cn("shrink-0", wide)}>
        <div className="flex h-10 items-center gap-2 border-b px-4">
          <span className="w-14 shrink-0 text-sm text-muted-foreground">Da</span>
          <Select value={String(form.accountId)} onValueChange={(v) => changeAccount(Number(v))}>
            <SelectTrigger
              size="sm"
              aria-label="Account da cui scrivere"
              className="h-7 min-w-0 border-0 bg-transparent px-1 shadow-none dark:bg-transparent"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {accounts.map((a) => (
                <SelectItem key={a.id} value={String(a.id)}>
                  <span
                    className="size-2.5 shrink-0 rounded-full"
                    style={{ background: accountColorCss(a.color) }}
                  />
                  {a.label} <span className="text-muted-foreground">{a.email}</span>
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
        <RecipientsField
          label="A"
          value={form.to}
          onChange={(to) => update({ to })}
          autoFocus={!reply && form.to.length === 0}
        >
          {!showCopies && (
            <button
              className="h-7 shrink-0 rounded-md px-2 text-xs text-muted-foreground hover:bg-hover hover:text-foreground"
              onClick={() => setShowCopies(true)}
            >
              Cc Ccn
            </button>
          )}
        </RecipientsField>
        {showCopies && (
          <>
            <RecipientsField label="Cc" value={form.cc} onChange={(cc) => update({ cc })} />
            <RecipientsField label="Ccn" value={form.bcc} onChange={(bcc) => update({ bcc })} />
          </>
        )}
        <div className="flex h-10 items-center gap-2 border-b px-4">
          <label htmlFor={`subject-${id}`} className="w-14 shrink-0 text-sm text-muted-foreground">
            Oggetto
          </label>
          <input
            id={`subject-${id}`}
            value={form.subject}
            onChange={(e) => update({ subject: e.target.value })}
            autoComplete="off"
            className="h-full min-w-0 flex-1 bg-transparent text-[15px] font-bold outline-none"
          />
        </div>
        <div className="border-b px-3 py-1">
          <EditorToolbar editor={editor}>
            {ai.shown && (
              <AiPill
                pressed={writing}
                aria-label="Scrivi con AI"
                title="Scrivi con AI"
                className="mr-1 phone:h-8 phone:px-2.5"
                onClick={() => setWriting((v) => !v)}
              >
                {isPhone ? "AI" : "Scrivi con AI"}
              </AiPill>
            )}
          </EditorToolbar>
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className={cn("flex min-h-full flex-col px-4 py-3", wide)}>
          {/* It scrolls with the text: with the keyboard of a phone there is little room. */}
          {writing && (
            <div className="-mx-1 mb-3">
              <Writer
                reply={reply}
                written={editor !== null && textBeforeSignature(editor).trim() !== ""}
                onAsk={askAi}
                onUse={useProposal}
                onClose={() => {
                  setWriting(false);
                  editor?.commands.focus();
                }}
              />
            </div>
          )}
          <RichEditor
            html={w.draft.bodyHtml}
            label="Testo del messaggio"
            autoFocus={reply || form.to.length > 0}
            onReady={setEditor}
            onChange={(bodyHtml) => update({ bodyHtml })}
            onFiles={addFiles}
            slash={slash}
            className={cn("text-[15px] leading-relaxed", !quote && "flex-1")}
          />
          {quote && form.keepQuote && (
            <div className="mt-3 flex flex-col gap-2">
              <div className="flex items-center gap-2">
                <button
                  aria-expanded={showQuote}
                  aria-label={showQuote ? "Nascondi il testo citato" : "Mostra il testo citato"}
                  title={showQuote ? "Nascondi il testo citato" : "Mostra il testo citato"}
                  onClick={() => setShowQuote((v) => !v)}
                  className="flex h-5 items-center rounded-full bg-hover px-2 text-muted-foreground hover:bg-border"
                >
                  <MoreHorizontal className="size-4" />
                </button>
                {showQuote && (
                  <button
                    onClick={() => update({ keepQuote: false })}
                    className="text-xs text-muted-foreground hover:text-foreground hover:underline"
                  >
                    Togli la citazione
                  </button>
                )}
              </div>
              {showQuote && (
                <MessageFrame
                  title="Testo citato"
                  body={{
                    html: quote,
                    plain: false,
                    remoteImages: 0,
                    trackersBlocked: 0,
                    imagesShown: true,
                  }}
                />
              )}
            </div>
          )}
        </div>
      </div>

      <div className={cn("flex shrink-0 flex-col gap-2 border-t px-3 py-2.5", wide)}>
        <FileChips files={form.attachments} onRemove={removeFile} />
        <div className="flex items-center gap-1 phone:gap-0">
          <div className="flex">
            <Button
              className="rounded-r-none"
              disabled={busy}
              title={`Invia${hint("send")}`}
              onClick={() => void send(null)}
            >
              {/* On a phone everything must fit in 360 pixels. */}
              <Send className="phone:hidden" /> Invia
            </Button>
            <SendLater tools={tools} disabled={busy} onSend={(at) => void send(at)} />
          </div>
          <FollowUp
            tools={tools}
            days={form.followUpDays}
            onChange={(followUpDays) => update({ followUpDays })}
          />
          <Separator orientation="vertical" className="mx-1 !h-5 phone:mx-0.5" />
          <Attach
            tools={tools}
            files={form.attachments}
            onChoose={() => fileInput.current?.click()}
            onRemove={removeFile}
          />
          <input
            ref={fileInput}
            type="file"
            multiple
            hidden
            onChange={(e) => {
              addFiles([...(e.target.files ?? [])]);
              e.target.value = "";
            }}
          />
          <Templates
            tools={tools}
            templates={templates}
            shortcut={hint("template")}
            onUse={insertTemplate}
            onSave={() => void saveAsTemplate()}
          />
          <SignaturePicker
            tools={tools}
            signatures={signatures}
            current={form.signatureId}
            onChoose={chooseSignature}
          />
          <Button
            variant="ghost"
            size="icon-sm"
            className={cn("ml-auto text-muted-foreground", TONE.destructive, TOOL)}
            aria-label="Elimina la bozza"
            title={`Elimina la bozza${hint("discard")}`}
            onClick={askToDiscard}
          >
            <Trash2 />
          </Button>
        </div>
      </div>

      {dropping && (
        <div className="pointer-events-none absolute inset-2 z-30 flex items-end justify-center rounded-xl border-2 border-dashed border-primary bg-selection/60 pb-20 text-sm font-medium">
          Rilascia per allegare. Le immagini rilasciate sul testo restano nel testo.
        </div>
      )}

      <DraftQuestion
        asking={asking}
        onClose={() => setAsking(null)}
        onKeep={() => void close()}
        onDiscard={() => void discard()}
      />
      <AlertDialog open={concerns !== null} onOpenChange={(o) => !o && setConcerns(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Vuoi inviarlo così?</AlertDialogTitle>
            <AlertDialogDescription asChild>
              <ul className="flex flex-col gap-1">
                {concerns?.list.map((c) => (
                  <li key={c}>{c}</li>
                ))}
              </ul>
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Torna al messaggio</AlertDialogCancel>
            <AlertDialogAction onClick={() => void send(concerns?.at ?? null, true)}>
              Invia comunque
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

/** Before the draft goes, or the window closes: keep it, or throw it away. */
function DraftQuestion({
  asking,
  onClose,
  onKeep,
  onDiscard,
}: {
  asking: "close" | "discard" | null;
  onClose: () => void;
  onKeep: () => void;
  onDiscard: () => void;
}) {
  // What it says must not change while it fades away.
  const [shown, setShown] = useState(asking);
  if (asking && asking !== shown) setShown(asking);
  const closing = shown === "close";
  return (
    <AlertDialog open={asking !== null} onOpenChange={(o) => !o && onClose()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>
            {closing ? "Vuoi mantenere la bozza?" : "Eliminare la bozza?"}
          </AlertDialogTitle>
          <AlertDialogDescription>
            {closing
              ? "Se la mantieni la ritrovi in Bozze e puoi finirla quando vuoi."
              : "Quello che hai scritto va perso e non si può recuperare."}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          {closing && <AlertDialogCancel className="sm:mr-auto">Annulla</AlertDialogCancel>}
          {!closing && <AlertDialogCancel>Mantieni la bozza</AlertDialogCancel>}
          <AlertDialogAction
            variant={closing ? "outline" : "destructive"}
            className={cn(closing && "text-destructive hover:text-destructive")}
            onClick={onDiscard}
          >
            <Trash2 /> Elimina la bozza
          </AlertDialogAction>
          {closing && <AlertDialogAction onClick={onKeep}>Mantieni la bozza</AlertDialogAction>}
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}

/** How a signature looks once the editor has read it, to tell whether it was edited. */
function originalSignature(editor: Editor, s: Signature): string | null {
  const holder = document.implementation.createHTMLDocument("").createElement("div");
  holder.innerHTML = signatureHtml(s);
  const doc = DOMParser.fromSchema(editor.schema).parse(holder);
  let text: string | null = null;
  doc.descendants((node) => {
    if (node.type.name === "signature") text ??= JSON.stringify(node.content.toJSON());
    return text === null;
  });
  return text;
}

function textBeforeSignature(editor: Editor): string {
  const { doc } = editor.state;
  return doc.textBetween(0, findSignature(editor)?.pos ?? doc.content.size, "\n", " ");
}

function textWithoutSignature(editor: Editor): string {
  const block = findSignature(editor);
  const { doc } = editor.state;
  if (!block) return doc.textContent;
  return [
    doc.textBetween(0, block.pos, "\n", " "),
    doc.textBetween(block.pos + block.size, doc.content.size, "\n", " "),
  ].join("\n");
}

function htmlWithoutSignature(editor: Editor): string {
  const holder = document.implementation.createHTMLDocument("").createElement("div");
  holder.innerHTML = editor.getHTML();
  holder.querySelectorAll("div[data-signature]").forEach((el) => el.remove());
  return holder.innerHTML;
}
