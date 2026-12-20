import { AnimatePresence, motion } from "motion/react";
import {
  Archive,
  ArrowLeft,
  Download,
  Folder,
  ImageIcon,
  Mail,
  MailOpen,
  MoreHorizontal,
  Forward,
  Reply,
  ReplyAll,
  Star,
  Tag,
  Trash2,
} from "lucide-react";
import { toast } from "sonner";

import { AccountBadge } from "@/components/mail/account-mark";
import { AttachmentCard } from "@/components/mail/attachment";
import { SenderAvatar } from "@/components/mail/sender-avatar";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Separator } from "@/components/ui/separator";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { formatSize } from "@/lib/attachments";
import { listDate, longDate } from "@/lib/format";
import { cn } from "@/lib/utils";

import { accounts, useMail } from "./store";
import type { Category, ThreadSummary } from "./types";

const CATEGORY_LABEL: Record<Category, string> = {
  people: "Persone",
  communications: "Comunicazioni",
  notifications: "Notifiche",
  newsletters: "Newsletter",
};

const FAKE_BODY = [
  "Ti scrivo per aggiornarti sugli ultimi sviluppi: abbiamo chiuso la prima parte del lavoro e adesso possiamo concentrarci sui dettagli che mancano.",
  "Se hai domande o vuoi che ne parliamo a voce, fammi sapere quando sei libero questa settimana. Martedì pomeriggio e giovedì mattina andrebbero bene per me.",
  "Grazie ancora per la disponibilità,",
];

export function Reader({ onBack }: { onBack?: () => void }) {
  const thread = useMail((s) => s.threads.find((t) => t.id === s.selectedId) ?? null);

  return (
    <section
      aria-label="Messaggio"
      className="flex h-full min-w-0 flex-col overflow-hidden rounded-island border bg-island shadow-island"
    >
      <AnimatePresence mode="wait" initial={false}>
        {thread ? (
          <motion.div
            key={thread.id}
            className="flex min-h-0 flex-1 flex-col"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.12 }}
          >
            <Toolbar thread={thread} onBack={onBack} />
            <div className="min-h-0 flex-1 overflow-y-auto">
              <ThreadView thread={thread} />
            </div>
          </motion.div>
        ) : (
          <motion.div
            key="empty"
            data-tauri-drag-region
            className="flex flex-1 flex-col items-center justify-center gap-3 text-muted-foreground"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
          >
            <Mail className="size-10" strokeWidth={1.1} />
            <p className="text-sm">Seleziona una conversazione</p>
          </motion.div>
        )}
      </AnimatePresence>
    </section>
  );
}

function ToolButton({
  label,
  icon: Icon,
  onClick,
  active,
}: {
  label: string;
  icon: typeof Archive;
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
          className={cn("text-muted-foreground", active && "text-warning")}
        >
          <Icon className="size-[18px]" strokeWidth={1.75} />
        </Button>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

function Toolbar({ thread, onBack }: { thread: ThreadSummary; onBack?: () => void }) {
  const remove = useMail((s) => s.remove);
  const toggleRead = useMail((s) => s.toggleRead);
  const toggleStar = useMail((s) => s.toggleStar);
  const later = () => toast("Questa azione arriva nella fase 3");
  return (
    <div data-tauri-drag-region className="flex h-12 shrink-0 items-center gap-0.5 border-b px-3">
      {onBack && <ToolButton label="Torna alla lista (Esc)" icon={ArrowLeft} onClick={onBack} />}
      <ToolButton label="Archivia (E)" icon={Archive} onClick={() => remove(thread.id)} />
      <ToolButton label="Cestina (#)" icon={Trash2} onClick={() => remove(thread.id)} />
      <Separator orientation="vertical" className="mx-1 !h-5" />
      <ToolButton label="Sposta in… (V)" icon={Folder} onClick={later} />
      <ToolButton label="Etichetta… (L)" icon={Tag} onClick={later} />
      <ToolButton
        label={thread.unread ? "Segna come letto" : "Segna come non letto"}
        icon={thread.unread ? MailOpen : Mail}
        onClick={() => toggleRead(thread.id)}
      />
      <ToolButton
        label={thread.starred ? "Togli speciale" : "Speciale (S)"}
        icon={Star}
        active={thread.starred}
        onClick={() => toggleStar(thread.id)}
      />
      <div className="flex-1" data-tauri-drag-region />
      <ToolButton label="Altro" icon={MoreHorizontal} onClick={later} />
    </div>
  );
}

function ThreadView({ thread }: { thread: ThreadSummary }) {
  const account = accounts.find((a) => a.id === thread.accountId)!;
  const sender = thread.participants[0]!;
  const images = thread.attachments.filter((a) => a.kind === "image");
  const files = thread.attachments.filter((a) => a.kind !== "image");
  const reply = () => toast("La risposta arriva nella fase 3");

  return (
    <article className="mx-auto flex max-w-3xl flex-col gap-5 px-8 pt-6 pb-10">
      <header className="flex flex-col gap-2.5">
        <h2 className="font-display text-2xl leading-8 font-semibold tracking-tight text-balance">
          {thread.subject}
        </h2>
        <div className="flex flex-wrap items-center gap-1.5">
          <AccountBadge account={account} />
          <Badge variant="secondary" className="rounded-full font-normal">
            {CATEGORY_LABEL[thread.category]}
          </Badge>
        </div>
      </header>

      {thread.messageCount > 1 && (
        <button className="flex items-center gap-3 rounded-xl border border-dashed px-4 py-2.5 text-left text-sm text-muted-foreground hover:bg-hover">
          <span className="flex -space-x-2">
            {thread.participants.map((p) => (
              <SenderAvatar key={p.email} person={p} size={22} className="ring-2 ring-island" />
            ))}
          </span>
          {thread.messageCount - 1} messaggi precedenti
        </button>
      )}

      <div className="flex flex-col gap-5">
        <div className="flex items-start gap-3">
          <SenderAvatar person={sender} size={40} />
          <div className="min-w-0 flex-1">
            <div className="flex items-baseline gap-2">
              <span className="truncate font-semibold" title={sender.email}>
                {sender.name}
              </span>
              <span className="truncate text-xs text-muted-foreground">{sender.email}</span>
              <span
                className="ml-auto shrink-0 text-xs text-muted-foreground tabular"
                title={longDate(thread.lastMessageAt)}
              >
                {listDate(thread.lastMessageAt)}
              </span>
            </div>
            <div className="text-xs text-muted-foreground">a me</div>
          </div>
        </div>

        <div className="space-y-3 pl-[52px] text-base leading-[1.65] text-foreground/90 select-text">
          <p>Ciao,</p>
          <p>{thread.snippet}</p>
          {FAKE_BODY.map((p) => (
            <p key={p}>{p}</p>
          ))}
          <p>{sender.name.split(" ")[0]}</p>
        </div>

        {(images.length > 0 || files.length > 0) && (
          <div className="flex flex-col gap-3 pl-[52px]">
            <div className="flex items-center gap-2 text-xs text-muted-foreground">
              {thread.attachments.length}{" "}
              {thread.attachments.length === 1 ? "allegato" : "allegati"} ·{" "}
              {formatSize(thread.attachments.reduce((s, a) => s + a.size, 0))}
              <Button
                variant="ghost"
                size="xs"
                className="ml-auto text-muted-foreground"
                onClick={reply}
              >
                <Download /> Salva tutti
              </Button>
            </div>
            {images.length > 0 && (
              <div className="flex flex-wrap gap-2">
                {images.map((img, i) => (
                  <div
                    key={i}
                    title={img.name}
                    className="flex h-28 w-40 flex-col items-center justify-center gap-1 rounded-[10px] border bg-hover text-muted-foreground"
                  >
                    <ImageIcon className="size-6" strokeWidth={1.5} />
                    <span className="max-w-[90%] truncate text-2xs">{img.name}</span>
                  </div>
                ))}
              </div>
            )}
            {files.length > 0 && (
              <div className="flex flex-wrap gap-2">
                {files.map((f, i) => (
                  <AttachmentCard key={i} attachment={f} />
                ))}
              </div>
            )}
          </div>
        )}

        <div className="flex flex-wrap gap-2 pt-2 pl-[52px]">
          <Button variant="outline" size="sm" onClick={reply}>
            <Reply /> Rispondi
          </Button>
          <Button variant="outline" size="sm" onClick={reply}>
            <ReplyAll /> Rispondi a tutti
          </Button>
          <Button variant="outline" size="sm" onClick={reply}>
            <Forward /> Inoltra
          </Button>
        </div>
      </div>
    </article>
  );
}
