import { useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import {
  AlarmClock,
  Archive,
  ArrowLeft,
  CalendarSearch,
  ChevronDown,
  Download,
  Folder,
  Forward,
  Hourglass,
  ImageOff,
  Inbox,
  Languages,
  Layers,
  Loader2,
  Mail,
  MailMinus,
  MailOpen,
  MessageCircleQuestionMark,
  Moon,
  MoreHorizontal,
  MoreVertical,
  OctagonAlert,
  PenLine,
  Reply,
  ReplyAll,
  Share2,
  ShieldCheck,
  Star,
  Sun,
  Tag,
  Trash2,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { toast } from "sonner";

import { AccountBadge } from "@/components/mail/account-mark";
import { AttachmentCard, AttachmentTile } from "@/components/mail/attachment";
import { SenderAvatar } from "@/components/mail/sender-avatar";
import { summaryKey, translationKey, useAi } from "@/features/ai/data";
import { FoundEvents } from "@/features/ai/found";
import { useFound } from "@/features/ai/found-data";
import { languageOf, wordsOf } from "@/features/ai/language";
import { QuickReplies } from "@/features/ai/replies";
import { AiIcon, AiPill } from "@/features/ai/spark";
import { Told } from "@/features/ai/summary";
import { InviteCard } from "@/features/calendar/invite-card";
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
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Separator } from "@/components/ui/separator";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { openDraftMessage, startCompose } from "@/features/compose/store";
import type { CommandError, MessageBody, ThreadAction } from "@/lib/bindings";
import { formatSize } from "@/lib/attachments";
import { listDate, longDate } from "@/lib/format";
import { isPhone } from "@/lib/platform";
import { useSettings } from "@/lib/settings";
import { displayKeys, keysFor, withReplyAll, type ShortcutId } from "@/lib/shortcuts";
import { api, isTauri, protocolUrl } from "@/lib/tauri";
import { useEffectiveTheme } from "@/lib/theme";
import { cn } from "@/lib/utils";

import { mailKeys, useAccounts, useFolders, useMessageBody, useThreadDetail } from "./data";
import { offered, useMailActions } from "./actions";
import { CATEGORY_INFO, reasonText } from "./categories";
import { canPreview, FilePreviewDialog } from "./file-preview";
import { readerController } from "./list-controller";
import { MessageFrame } from "./message-frame";
import { recipientsLine } from "./people";
import { snoozeWhen } from "./snooze";
import { useMail } from "./store";
import { TONE, type Tone } from "./tones";
import {
  personOf,
  toSummary,
  type Account,
  type Attachment,
  type Message,
  type ThreadSummary,
} from "./types";

/** "Subito": passing over a conversation with the arrows does not mark it as read. */
const AT_ONCE = 500;

const attachmentUrl = (id: number) => protocolUrl("flymail-att", String(id));

function errorText(e: unknown): string {
  const kind = (e as CommandError | undefined)?.kind;
  if (kind === "accountUnavailable") return "L'account non è collegato: ricollegalo per leggere.";
  if (kind === "network") return "Non riesco a raggiungere il server. Riprova tra poco.";
  if (kind === "googleRevoked") return "Google ha revocato l'accesso: ricollega l'account.";
  return "Non è stato possibile caricare il messaggio.";
}

export function Reader({ onBack }: { onBack?: () => void }) {
  const selectedId = useMail((s) => s.selectedId);
  const detail = useThreadDetail(selectedId);
  const thread = detail.data ? toSummary(detail.data.thread) : null;
  useMarkRead(selectedId, thread);

  return (
    <section
      aria-label="Messaggio"
      className="flex h-full min-w-0 flex-col overflow-hidden rounded-island border surface shadow-island"
    >
      <AnimatePresence mode="wait" initial={false}>
        {selectedId !== null && thread && detail.data ? (
          <motion.div
            key={thread.id}
            className="flex min-h-0 flex-1 flex-col"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            // The next conversation must not wait for this one to fade away.
            exit={{ opacity: 0, transition: { duration: 0 } }}
            transition={{ duration: 0.12 }}
          >
            <Toolbar thread={thread} messages={detail.data.messages} onBack={onBack} />
            <div data-reader tabIndex={-1} className="min-h-0 flex-1 overflow-y-auto outline-none">
              <ThreadView thread={thread} messages={detail.data.messages} />
            </div>
            {isPhone && <Answers messages={detail.data.messages} />}
          </motion.div>
        ) : (
          <motion.div
            key="empty"
            data-tauri-drag-region
            className="flex flex-1 flex-col items-center justify-center gap-3 text-muted-foreground"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            // Between two conversations it is there for an instant.
            exit={{ opacity: 0, transition: { duration: 0 } }}
          >
            {selectedId !== null && detail.isLoading ? (
              <Loader2 className="size-6 animate-spin" />
            ) : (
              <>
                <Mail className="size-10" strokeWidth={1.1} />
                <p className="text-sm">Seleziona una conversazione</p>
              </>
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </section>
  );
}

/** Opening a conversation marks it as read, once: "Segna come non letto" stays. */
function useMarkRead(selectedId: number | null, thread: ThreadSummary | null) {
  const actions = useMailActions();
  const { readAfter } = useSettings().inbox;
  const handled = useRef<number | null>(null);
  const loaded = thread !== null && thread.id === selectedId;
  const unread = loaded && thread.unread;
  useEffect(() => {
    if (selectedId === null) handled.current = null;
    if (!loaded || readAfter === null || handled.current === selectedId) return;
    const id = setTimeout(
      () => {
        handled.current = selectedId;
        if (unread) void actions.run([selectedId!], { kind: "read" }, { quiet: true });
      },
      readAfter * 1000 || AT_ONCE,
    );
    return () => clearTimeout(id);
  }, [selectedId, loaded, unread, readAfter, actions]);
}

function ToolButton({
  label,
  icon: Icon,
  onClick,
  active,
  tone = "primary",
}: {
  label: string;
  icon: typeof Archive;
  /** `null`: it only goes somewhere. */
  tone?: Tone | null;
  onClick?: () => void;
  active?: boolean;
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={label}
          onClick={onClick}
          className={cn("text-muted-foreground", active && "text-warning", tone && TONE[tone])}
        >
          <Icon className={cn("size-[18px]", active && "pop fill-current")} strokeWidth={1.75} />
        </Button>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

type ReplyMode = "reply" | "replyAll" | "forward";

function answer(mode: ReplyMode, messages: Message[]): boolean {
  // A draft of the reply already in the conversation is not what one replies to.
  const last = messages.findLast((m) => !m.isDraft);
  if (!last) return false;
  void startCompose({ mode, source: last });
  return true;
}

/** On a phone the answers are under the thumb: the usual one is the widest. */
function Answers({ messages }: { messages: Message[] }) {
  const { replyAll } = useSettings().compose;
  const last = messages.findLast((m) => !m.isDraft);
  if (!last) return null;
  const everybody = replyAll && last.to.length + last.cc.length > 1;
  const reply = { mode: "reply" as const, label: "Rispondi", icon: Reply };
  const all = { mode: "replyAll" as const, label: "Rispondi a tutti", icon: ReplyAll };
  const [main, second] = everybody ? [all, reply] : [reply, all];
  const MainIcon = main.icon;
  return (
    <div className="grid shrink-0 grid-cols-[4fr_1fr_1fr] gap-2 border-t px-3 py-2">
      <Button
        className="rounded-full transition-[scale] active:scale-[0.97]"
        onClick={() => answer(main.mode, messages)}
      >
        <MainIcon /> {main.label}
      </Button>
      {[second, { mode: "forward" as const, label: "Inoltra", icon: Forward }].map(
        ({ mode, label, icon: Icon }) => (
          <Button
            key={mode}
            variant="secondary"
            className="min-w-0 rounded-full px-0 text-primary transition-[scale] active:scale-[0.94] has-[>svg]:px-0"
            aria-label={label}
            title={label}
            onClick={() => answer(mode, messages)}
          >
            <Icon />
          </Button>
        ),
      )}
    </div>
  );
}

function Toolbar({
  thread,
  messages,
  onBack,
}: {
  thread: ThreadSummary;
  messages: Message[];
  onBack?: () => void;
}) {
  const actions = useMailActions();
  const setPicker = useMail((s) => s.setPicker);
  const { shortcuts, compose } = useSettings();
  const custom = withReplyAll(shortcuts.custom, compose.replyAll);
  const folders = useFolders();
  const folderId = useMail((s) => s.folderId);
  const role = folders.find((f) => f.key === folderId)?.role ?? "custom";
  const away = role === "trash" || role === "spam";
  const can = offered(role);
  const ids = [thread.id];
  const run = (action: ThreadAction) => () => void actions.run(ids, action);
  const name = (label: string, id: ShortcutId) => {
    const keys = keysFor(id, custom)[0];
    return keys ? `${label} (${displayKeys(keys)})` : label;
  };
  const more = (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Altro"
          title="Altro"
          className="text-muted-foreground"
        >
          {isPhone ? (
            <MoreVertical className="size-[18px]" strokeWidth={1.75} />
          ) : (
            <MoreHorizontal className="size-[18px]" strokeWidth={1.75} />
          )}
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        {can.spam && (
          <DropdownMenuItem onSelect={run({ kind: "spam" })}>
            <OctagonAlert className="text-destructive" /> Segnala come spam
          </DropdownMenuItem>
        )}
        <DropdownMenuItem onSelect={() => setPicker({ kind: "category", threads: ids })}>
          <Layers className="text-organize" /> Cambia categoria…
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
  return (
    <div
      data-tauri-drag-region
      className="flex h-12 shrink-0 items-center gap-0.5 border-b px-3 phone:h-13 phone:gap-0 phone:px-1 phone:[&>button]:w-auto phone:[&>button]:min-w-0! phone:[&>button]:flex-1"
    >
      {onBack && (
        <ToolButton
          label={name("Torna alla lista", "back")}
          icon={ArrowLeft}
          tone={isPhone ? null : "primary"}
          onClick={onBack}
        />
      )}
      {away && (
        <ToolButton label="Riporta in arrivo" icon={Inbox} onClick={run({ kind: "toInbox" })} />
      )}
      {role !== "trash" && (
        <ToolButton
          label={name("Cestina", "trash")}
          icon={Trash2}
          tone="destructive"
          onClick={run({ kind: "trash" })}
        />
      )}
      {!away && can.archive && (
        <ToolButton
          label={name("Archivia", "archive")}
          icon={Archive}
          tone="success"
          onClick={run({ kind: "archive" })}
        />
      )}
      {can.snooze && (
        <ToolButton
          label={name("Ricorda dopo…", "snooze")}
          icon={AlarmClock}
          tone="later"
          onClick={() => setPicker({ kind: "snooze", threads: ids })}
        />
      )}
      <Separator orientation="vertical" className="mx-1 !h-5 phone:hidden" />
      <ToolButton
        label={name("Sposta in…", "move")}
        icon={Folder}
        tone="organize"
        onClick={() => setPicker({ kind: "move", threads: ids })}
      />
      <ToolButton
        label={name("Etichetta…", "label")}
        icon={Tag}
        tone="organize"
        onClick={() => setPicker({ kind: "label", threads: ids })}
      />
      <ToolButton
        label={
          thread.unread ? name("Segna come letto", "read") : name("Segna come non letto", "unread")
        }
        icon={thread.unread ? MailOpen : Mail}
        onClick={() => {
          void actions.toggleRead(thread);
          // Unread again: it is for later. On a phone the list is a screen away.
          if (isPhone && !thread.unread) onBack?.();
        }}
      />
      <ToolButton
        label={name(thread.starred ? "Togli speciale" : "Speciale", "star")}
        icon={Star}
        tone="warning"
        active={thread.starred}
        onClick={() => void actions.toggleStar(thread)}
      />
      {!isPhone && (
        <>
          <Separator orientation="vertical" className="mx-1 !h-5" />
          {(compose.replyAll
            ? (["replyAll", "reply"] as const)
            : (["reply", "replyAll"] as const)
          ).map((mode) => (
            <ToolButton
              key={mode}
              label={name(mode === "reply" ? "Rispondi" : "Rispondi a tutti", mode)}
              icon={mode === "reply" ? Reply : ReplyAll}
              onClick={() => answer(mode, messages)}
            />
          ))}
          <ToolButton
            label={name("Inoltra", "forward")}
            icon={Forward}
            onClick={() => answer("forward", messages)}
          />
          <div className="flex-1" data-tauri-drag-region />
        </>
      )}
      {more}
    </div>
  );
}

function ThreadView({ thread, messages }: { thread: ThreadSummary; messages: Message[] }) {
  const { accounts } = useAccounts();
  const { newestFirst } = useSettings().inbox;
  const account = accounts.find((a) => a.id === thread.accountId);
  const last = messages[messages.length - 1];
  const actions = useMailActions();
  const folderId = useMail((s) => s.folderId);
  const role = useFolders().find((f) => f.key === folderId)?.role;
  // Never from the spam: it would only tell them that somebody reads.
  const list = messages.findLast((m) => m.unsubscribe !== null);
  // The last message and the unread ones start open; the others are one line each.
  const [open, setOpen] = useState<Set<number>>(
    () =>
      new Set(messages.filter((m, i) => i === messages.length - 1 || !m.isRead).map((m) => m.id)),
  );
  const [showAll, setShowAll] = useState(messages.length <= 4);
  const hidden = showAll ? [] : messages.slice(1, -2).filter((m) => !open.has(m.id));
  const hiddenIds = new Set(hidden.map((m) => m.id));
  const article = useRef<HTMLElement>(null);
  // To people, about the last thing they wrote.
  const latest = messages.findLast((m) => !m.isDraft);
  const answerable =
    latest && latest.category === "people" && latest.from?.email !== account?.email ? latest : null;
  const category = CATEGORY_INFO[thread.category];
  const CategoryIcon = category.icon;
  const current = useRef(messages.length - 1);

  useEffect(() => {
    readerController.current = {
      reply: (mode) => answer(mode, messages),
      step: (delta) => {
        const next = current.current + (newestFirst ? -delta : delta);
        const m = messages[next];
        if (!m) return false;
        current.current = next;
        setShowAll(true);
        setOpen((s) => new Set(s).add(m.id));
        // After the message has opened.
        setTimeout(() => {
          article.current
            ?.querySelector(`[data-message-id="${m.id}"]`)
            ?.scrollIntoView({ block: "start", behavior: "smooth" });
        }, 30);
        return true;
      },
    };
    return () => {
      readerController.current = null;
    };
  }, [messages, newestFirst]);

  const shown = messages.map((m, i) => {
    if (hiddenIds.has(m.id)) {
      if (m.id !== hidden[0]!.id) return null;
      return (
        <button
          key="more"
          onClick={() => setShowAll(true)}
          className="flex items-center gap-3 rounded-xl border border-dashed px-4 py-2 text-left text-sm text-muted-foreground hover:bg-hover"
        >
          {hidden.length} messaggi precedenti
        </button>
      );
    }
    return open.has(m.id) ? (
      <MessageView
        key={m.id}
        message={m}
        account={account}
        onCollapse={
          i < messages.length - 1
            ? () => setOpen((s) => new Set([...s].filter((x) => x !== m.id)))
            : undefined
        }
      />
    ) : (
      <CollapsedMessage
        key={m.id}
        message={m}
        onOpen={() => setOpen((s) => new Set(s).add(m.id))}
      />
    );
  });

  return (
    <article
      ref={article}
      className="mx-auto flex max-w-3xl flex-col gap-4 px-8 pt-6 pb-10 phone:px-4 phone:pt-4 phone:pb-6"
    >
      <header className="flex flex-col gap-2.5">
        <h2 className="font-display text-2xl leading-8 font-semibold tracking-tight text-balance phone:text-xl phone:leading-7 select-text">
          {thread.subject}
        </h2>
        <div className="flex flex-wrap items-center gap-1.5">
          {account && <AccountBadge account={account} />}
          <Badge
            variant="secondary"
            className="gap-1 rounded-full font-normal"
            title={reasonText(last?.categoryReason ?? null) || undefined}
          >
            <CategoryIcon className={category.tone} strokeWidth={2} />
            {category.label}
          </Badge>
          {thread.snoozedUntil !== null && (
            <Badge variant="secondary" className="gap-1 rounded-full font-normal text-primary">
              {thread.waitingReply && !thread.reminded ? (
                <Hourglass className="size-3" />
              ) : (
                <AlarmClock className="size-3" />
              )}
              {reminderText(thread, thread.snoozedUntil)}
            </Badge>
          )}
          {list && role !== "spam" && role !== "trash" && (
            <button
              type="button"
              onClick={() => actions.unsubscribe(list, account?.email ?? "")}
              className="flex h-5.5 items-center gap-1 rounded-full px-2 text-xs text-muted-foreground hover:bg-hover hover:text-foreground phone:h-8 phone:border phone:px-3"
            >
              <MailMinus className="size-3" /> Disiscriviti
            </button>
          )}
        </div>
      </header>

      {newestFirst ? shown.reverse() : shown}
      {answerable && role !== "spam" && role !== "trash" && (
        <QuickReplies
          key={answerable.id}
          message={answerable}
          name={account?.displayName ?? null}
        />
      )}
    </article>
  );
}

function reminderText(t: ThreadSummary, until: number): string {
  if (t.waitingReply)
    return t.reminded ? "Nessuna risposta" : `Se non rispondono ti avviso ${snoozeWhen(until)}`;
  return t.reminded ? "Promemoria" : `Torna ${snoozeWhen(until)}`;
}

function CollapsedMessage({ message: m, onOpen }: { message: Message; onOpen: () => void }) {
  const sender = personOf(m.from, m.category !== "people");
  return (
    <button
      data-message-id={m.id}
      onClick={onOpen}
      className="flex items-center gap-3 rounded-xl px-2 py-2 text-left hover:bg-hover"
    >
      <SenderAvatar person={sender} size={28} />
      <span className="w-36 shrink-0 truncate phone:w-24 text-sm font-medium">{sender.name}</span>
      <span className="min-w-0 flex-1 truncate text-sm text-muted-foreground">{m.snippet}</span>
      <span className="shrink-0 text-xs text-muted-foreground tabular">
        {listDate(m.receivedAt)}
      </span>
    </button>
  );
}

function MessageView({
  message: m,
  account,
  onCollapse,
}: {
  message: Message;
  account: Account | undefined;
  onCollapse?: () => void;
}) {
  const sender = personOf(m.from, m.category !== "people");
  const body = useMessageBody(m.id, true);
  const files = m.attachments.filter((a) => !a.isInline);
  const { darkMail } = useSettings().appearance;
  const adaptable = useEffectiveTheme() === "dark" && body.data?.plain === false;
  // The user's choice for this message; otherwise the settings decide.
  const [choice, setChoice] = useState<boolean | null>(null);
  const original = choice ?? !darkMail;
  const ai = useAi();
  const client = useQueryClient();
  // Already asked for: they are there again.
  const [summary, setSummary] = useState(() => client.getQueryData(summaryKey(m.id)) !== undefined);
  const [translation, setTranslation] = useState(
    () => client.getQueryData(translationKey(m.id)) !== undefined,
  );
  const found = useFound(m.id, body.data !== undefined && !m.isDraft);
  const html = body.data?.html;
  const language = useMemo(
    () => (html && ai.shown ? languageOf(wordsOf(html)) : null),
    [html, ai.shown],
  );
  const foreign = language !== null && language !== "it";

  return (
    <div data-message-id={m.id} className="flex scroll-mt-4 flex-col gap-4">
      {m.isDraft && (
        <div className="flex items-center gap-2 rounded-[10px] bg-hover px-3 py-1.5 text-sm">
          <PenLine className="size-4 text-drafts" strokeWidth={1.75} />
          <span className="flex-1">Bozza</span>
          <Button size="xs" onClick={() => void openDraftMessage(m.id)}>
            Continua a scrivere
          </Button>
        </div>
      )}
      <div className="flex items-start gap-3" onClick={onCollapse}>
        <SenderAvatar person={sender} size={40} />
        <div className="min-w-0 flex-1">
          <div className="flex items-baseline gap-2">
            <span className="truncate font-semibold" title={sender.email}>
              {sender.name}
            </span>
            <span className="truncate text-xs text-muted-foreground select-text phone:hidden">
              {sender.email}
            </span>
            <span
              className="ml-auto shrink-0 text-xs text-muted-foreground tabular phone:hidden"
              title={longDate(m.receivedAt)}
            >
              {listDate(m.receivedAt)}
            </span>
          </div>
          <div className="truncate text-xs text-muted-foreground">
            {isPhone && `${listDate(m.receivedAt)} · `}
            {recipientsLine(m, account?.email ?? "")}
          </div>
        </div>
        {ai.shown && !m.isDraft && (
          <div className="flex shrink-0 gap-1" onClick={(e) => e.stopPropagation()}>
            {foreign && !isPhone && (
              <AiPill
                icon={Languages}
                pressed={translation}
                onClick={() => setTranslation(!translation)}
              >
                Traduci
              </AiPill>
            )}
            <div className="flex">
              <AiPill
                pressed={summary}
                title="Riassumi con l'AI"
                className="rounded-r-none pr-2 phone:pr-2.5"
                onClick={() => setSummary(!summary)}
              >
                Riassumi
              </AiPill>
              <DropdownMenu>
                <DropdownMenuTrigger asChild>
                  <button
                    type="button"
                    aria-label="Altro con l'AI"
                    title="Altro con l'AI"
                    className="ai-soft flex h-7 w-6 items-center justify-center rounded-r-full border-l border-ai/25 pr-0.5 text-ai outline-none hover:brightness-105 focus-visible:ring-[3px] focus-visible:ring-ai/40 phone:h-9 phone:w-8"
                  >
                    <ChevronDown className="size-3.5" />
                  </button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" className="min-w-52">
                  <DropdownMenuItem onSelect={() => setTranslation(true)}>
                    <AiIcon icon={Languages} /> Traduci in italiano
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    disabled={found.look.isPending}
                    onSelect={() => found.look.mutate()}
                  >
                    <AiIcon icon={CalendarSearch} /> Cerca eventi e biglietti
                  </DropdownMenuItem>
                  <DropdownMenuItem onSelect={() => askAbout()}>
                    <AiIcon icon={MessageCircleQuestionMark} /> Chiedi altro…
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenu>
            </div>
          </div>
        )}
        {adaptable && (
          <Button
            variant="ghost"
            size="icon-xs"
            className="text-muted-foreground"
            aria-label={original ? "Adatta al tema scuro" : "Mostra con i colori originali"}
            title={original ? "Adatta al tema scuro" : "Mostra con i colori originali"}
            onClick={(e) => {
              e.stopPropagation();
              setChoice(!original);
            }}
          >
            {original ? <Moon /> : <Sun />}
          </Button>
        )}
      </div>

      {ai.shown &&
        ((foreign && isPhone && !translation) ||
          (found.findings?.likely &&
            !found.automatic &&
            !found.look.isPending &&
            !found.look.isError)) && (
          <div className="flex flex-wrap gap-1.5 pl-[52px] phone:pl-0">
            {foreign && isPhone && !translation && (
              <AiPill icon={Languages} onClick={() => setTranslation(true)}>
                Traduci
              </AiPill>
            )}
            {found.findings?.likely && !found.automatic && (
              <AiPill icon={CalendarSearch} onClick={() => found.look.mutate()}>
                Trova l'evento e aggiungilo al calendario
              </AiPill>
            )}
          </div>
        )}
      <AnimatePresence initial={false}>
        {summary && (
          <Told key="summary" kind="summary" messageId={m.id} onClose={() => setSummary(false)} />
        )}
        {translation && (
          <Told
            key="translation"
            kind="translation"
            messageId={m.id}
            onClose={() => setTranslation(false)}
          />
        )}
      </AnimatePresence>
      <FoundEvents messageId={m.id} found={found} />

      {(m.hasCalendarInvite || m.attachments.some((a) => a.kind === "calendar")) && (
        <div className="pl-[52px] phone:pl-0">
          <InviteCard messageId={m.id} accountId={m.accountId} />
        </div>
      )}

      <div className="pl-[52px] select-text phone:pl-0">
        {body.isLoading ? (
          <div className="flex flex-col gap-2 py-2" aria-label="Caricamento del messaggio">
            <div className="h-3 w-4/5 animate-pulse rounded bg-hover" />
            <div className="h-3 w-3/5 animate-pulse rounded bg-hover" />
            <div className="h-3 w-2/3 animate-pulse rounded bg-hover" />
          </div>
        ) : body.isError ? (
          <div className="flex flex-col gap-2 text-sm text-muted-foreground">
            <p>{m.snippet}</p>
            <p className="text-destructive">{errorText(body.error)}</p>
            <Button
              size="xs"
              variant="outline"
              className="self-start"
              onClick={() => void body.refetch()}
            >
              Riprova
            </Button>
          </div>
        ) : body.data ? (
          <div className="flex flex-col gap-2">
            <ImagesBanner messageId={m.id} body={body.data} />
            <MessageFrame
              body={body.data}
              title={`Messaggio di ${sender.name}`}
              original={original}
            />
          </div>
        ) : null}
      </div>

      {files.length > 0 && <Attachments message={m} files={files} />}
    </div>
  );
}

/** The panel of the AI, already on this conversation. */
const askAbout = () => useMail.getState().setCommander(true, "", true);

/** "Remote images blocked · Load · Always from this sender" (docs/UI_SPEC.md §5). */
function ImagesBanner({ messageId, body }: { messageId: number; body: MessageBody }) {
  const client = useQueryClient();
  const show = async (scope: "once" | "sender") => {
    await api.mail.showRemoteImages(messageId, scope);
    await client.invalidateQueries({ queryKey: mailKeys.body(messageId) });
  };
  const { remoteImages } = useSettings().privacy;
  const blocked = body.remoteImages > 0 && !body.imagesShown;
  // "Never load": say so without offering a way around the user's own choice.
  const never = remoteImages === "block";
  // With the images loaded nothing is missing: a tracker less is no news.
  if (!blocked) return null;
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-[10px] bg-hover px-3 py-1.5 text-xs text-muted-foreground">
      <ImageOff className="size-3.5" strokeWidth={1.75} />
      <span>Immagini remote bloccate</span>
      {!never && (
        <>
          <button
            className="font-medium text-primary hover:underline"
            onClick={() => void show("once")}
          >
            Carica
          </button>
          <button
            className="font-medium text-primary hover:underline"
            onClick={() => void show("sender")}
          >
            Sempre da questo mittente
          </button>
        </>
      )}
      {body.trackersBlocked > 0 && (
        <span className="ml-auto flex items-center gap-1" title="Pixel di tracciamento rimossi">
          <ShieldCheck className="size-3.5" strokeWidth={1.75} />
          {body.trackersBlocked === 1
            ? "1 tracciatore bloccato"
            : `${body.trackersBlocked} tracciatori bloccati`}
        </span>
      )}
    </div>
  );
}

function Attachments({ message, files }: { message: Message; files: Attachment[] }) {
  const [viewer, setViewer] = useState<Attachment | null>(null);
  const [preview, setPreview] = useState<Attachment | null>(null);
  const [suspicious, setSuspicious] = useState<{ id: number; reason: string } | null>(null);
  const images = files.filter((a) => a.kind === "image");
  const others = files.filter((a) => a.kind !== "image");
  const size = files.reduce((s, a) => s + (a.size ?? 0), 0);

  const save = async (id: number, force = false) => {
    try {
      const r = await api.mail.saveAttachment(id, force);
      if (r.outcome === "saved") {
        // On a phone the path is only an address to open it with.
        if (isPhone)
          toast.success("Salvato in Download", {
            action: {
              label: "Apri",
              onClick: () => void api.phone.view(r.path).catch((e) => toast.error(errorText(e))),
            },
          });
        else toast.success("Allegato salvato", { description: r.path });
      } else if (r.outcome === "suspicious") setSuspicious({ id, reason: r.reason });
      else if (!isTauri) toast("Il salvataggio funziona nell'app installata");
    } catch (e) {
      toast.error(errorText(e));
    }
  };
  /** Gives it to another app of the phone. */
  const handOver = async (id: number, share: boolean, force = false) => {
    try {
      const r = await api.phone.handOver(id, share, force);
      if (r.outcome === "suspicious") setSuspicious({ id, reason: r.reason });
      else if (!isTauri) toast("Funziona nell'app installata");
    } catch (e) {
      toast.error(errorText(e));
    }
  };
  const saveAll = async () => {
    try {
      const r = await api.mail.saveAllAttachments(message.id);
      if (r.cancelled) {
        if (!isTauri) toast("Il salvataggio funziona nell'app installata");
        return;
      }
      toast.success(r.saved === 1 ? "1 allegato salvato" : `${r.saved} allegati salvati`, {
        description:
          r.skipped.length > 0 ? `Programmi non salvati: ${r.skipped.join(", ")}` : undefined,
      });
    } catch (e) {
      toast.error(errorText(e));
    }
  };

  return (
    <div className="flex flex-col gap-3 pl-[52px] phone:pl-0">
      <div className="flex items-center gap-2 text-xs text-muted-foreground">
        {files.length} {files.length === 1 ? "allegato" : "allegati"} · {formatSize(size)}
        {files.length > 1 && (
          <Button
            variant="ghost"
            size="xs"
            className="ml-auto text-muted-foreground"
            onClick={() => void saveAll()}
          >
            <Download /> Salva tutti
          </Button>
        )}
      </div>
      {images.length > 0 && (
        <div className="flex flex-wrap gap-2">
          {images.map((img) => (
            <ImageThumb key={img.id} image={img} onOpen={() => setViewer(img)} />
          ))}
        </div>
      )}
      {others.length > 0 && (
        <div className="flex flex-wrap gap-2">
          {others.map((f) => (
            <AttachmentCard
              key={f.id}
              attachment={{ name: f.filename, kind: f.kind, size: f.size ?? 0 }}
              onPreview={
                canPreview(f)
                  ? () => setPreview(f)
                  : isPhone
                    ? () => void handOver(f.id, false)
                    : undefined
              }
              onSave={() => void save(f.id)}
              onShare={isPhone ? () => void handOver(f.id, true) : undefined}
            />
          ))}
        </div>
      )}

      <Dialog open={viewer !== null} onOpenChange={(o) => !o && setViewer(null)}>
        <DialogContent className="max-w-[min(90vw,1100px)] gap-3">
          <DialogTitle className="truncate pr-8 text-sm">{viewer?.filename}</DialogTitle>
          <DialogDescription className="sr-only">
            Anteprima dell'immagine allegata
          </DialogDescription>
          {viewer && (
            <>
              <img
                src={attachmentUrl(viewer.id)}
                alt={viewer.filename}
                className="max-h-[75vh] w-full rounded-lg object-contain"
              />
              <div className="flex justify-end gap-2">
                {isPhone && (
                  <Button variant="outline" onClick={() => void handOver(viewer.id, true)}>
                    <Share2 /> Condividi
                  </Button>
                )}
                <Button onClick={() => void save(viewer.id)}>
                  <Download /> Salva
                </Button>
              </div>
            </>
          )}
        </DialogContent>
      </Dialog>

      <FilePreviewDialog
        file={preview}
        onClose={() => setPreview(null)}
        onSave={(id) => void save(id)}
        onSuspicious={(id, reason) => {
          setPreview(null);
          setSuspicious({ id, reason });
        }}
        errorText={errorText}
      />

      <AlertDialog open={suspicious !== null} onOpenChange={(o) => !o && setSuspicious(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Questo allegato è un programma</AlertDialogTitle>
            <AlertDialogDescription>
              {suspicious?.reason} Aprilo solo se lo aspettavi da questo mittente: i programmi
              ricevuti per email sono il modo più comune per installare virus.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Non salvare</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => suspicious && void save(suspicious.id, true)}
            >
              Salva comunque
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

function ImageThumb({ image, onOpen }: { image: Attachment; onOpen: () => void }) {
  const [failed, setFailed] = useState(!isTauri);
  return (
    <button
      onClick={onOpen}
      title={`${image.filename} · ${formatSize(image.size ?? 0)}`}
      className="relative flex h-28 w-40 items-center justify-center overflow-hidden rounded-[10px] border bg-hover"
    >
      {failed ? (
        <AttachmentTile kind="image" filename={image.filename} />
      ) : (
        <img
          src={attachmentUrl(image.id)}
          alt={image.filename}
          loading="lazy"
          onError={() => setFailed(true)}
          className="size-full object-cover"
        />
      )}
    </button>
  );
}
