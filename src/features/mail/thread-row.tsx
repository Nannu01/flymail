import { Archive, CalendarCheck, Mail, MailOpen, Paperclip, Star, Trash2 } from "lucide-react";
import { memo } from "react";
import { toast } from "sonner";

import { AccountDot } from "@/components/mail/account-mark";
import { AttachmentChip } from "@/components/mail/attachment";
import { SenderAvatar } from "@/components/mail/sender-avatar";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuLabel,
  ContextMenuSeparator,
  ContextMenuSub,
  ContextMenuSubContent,
  ContextMenuSubTrigger,
  ContextMenuTrigger,
} from "@/components/ui/context-menu";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { CategoryScope } from "@/lib/bindings";
import { accountColorCss } from "@/lib/colors";
import { listDate } from "@/lib/format";
import type { Appearance } from "@/lib/settings-model";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";
import { useQueryClient } from "@tanstack/react-query";

import { invalidateMail, mailKeys } from "./data";
import { useMail } from "./store";
import { CATEGORY_INFO, CATEGORY_ORDER } from "./categories";
import type { Account, Category, ThreadSummary } from "./types";

const later = () => toast("Le azioni sui messaggi arrivano nella fase 3");

export const ThreadRow = memo(function ThreadRow({
  thread: t,
  account,
  selected,
  showAccount,
  appearance,
  showCategory = false,
}: {
  thread: ThreadSummary;
  account: Account | undefined;
  selected: boolean;
  showAccount: boolean;
  appearance: Appearance;
  /** Classic layout and search results: the category as a small badge. */
  showCategory?: boolean;
}) {
  const select = useMail((s) => s.select);
  const accountColor = account ? accountColorCss(account.color) : "var(--muted-foreground)";
  const indicator = showAccount && account ? appearance.accountIndicator : "none";
  const sender = t.participants[0]!;
  // One sender: full name. Several: first names, as in a conversation.
  const senders =
    t.participants.length === 1
      ? sender.name
      : t.participants.map((p) => (p.brand ? p.name : p.name.split(" ")[0])).join(", ");
  const compact = appearance.density === "compact";
  const showChips = appearance.showAttachmentChips && t.attachments.length > 0 && !compact;

  return (
    <CategoryMenu thread={t}>
      <div
        id={`thread-${t.id}`}
        data-thread-id={t.id}
        role="option"
        aria-selected={selected}
        aria-label={[
          t.unread ? "Non letto" : null,
          senders,
          t.subject,
          listDate(t.lastMessageAt),
          showAccount ? account?.label : null,
          t.attachmentCount > 0 ? `${t.attachmentCount} allegati` : null,
        ]
          .filter(Boolean)
          .join(", ")}
        onClick={(e) => {
          // Not for clicks in the context menu, which bubble here through its portal.
          if (e.currentTarget.contains(e.target as Node)) select(t.id);
        }}
        className={cn(
          "group relative flex h-full cursor-default gap-3 rounded-[10px] px-3 transition-colors",
          compact ? "items-center" : "py-2.5",
          selected ? "bg-selection" : "hover:bg-hover",
        )}
      >
        {indicator === "stripe" && (
          <span
            aria-hidden
            className="absolute top-2.5 bottom-2.5 left-0.5 w-[3px] rounded-full"
            style={{ background: accountColor }}
          />
        )}

        {appearance.showAvatars && (
          <div className={cn(!compact && "pt-0.5")}>
            <SenderAvatar
              person={sender}
              size={compact ? 24 : 36}
              className={
                indicator === "ring"
                  ? "shadow-[0_0_0_2px_var(--island),0_0_0_4px_var(--ring-color)]"
                  : undefined
              }
              style={
                indicator === "ring"
                  ? ({ "--ring-color": accountColor } as React.CSSProperties)
                  : undefined
              }
            />
          </div>
        )}

        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            {t.unread && (
              <span aria-label="Non letto" className="size-2 shrink-0 rounded-full bg-primary" />
            )}
            <span
              className={cn(
                "truncate text-sm",
                t.unread ? "font-semibold" : "font-medium text-foreground/85",
              )}
            >
              {senders}
            </span>
            {t.messageCount > 1 && (
              <span className="shrink-0 text-xs text-muted-foreground tabular">
                {t.messageCount}
              </span>
            )}
            {compact && (
              <span className="min-w-0 flex-1 truncate text-sm text-muted-foreground">
                <span className={cn(t.unread && "text-foreground")}>{t.subject}</span> — {t.snippet}
              </span>
            )}
            <span className="ml-auto flex shrink-0 items-center gap-1.5 pl-2 text-xs text-muted-foreground tabular group-hover:invisible">
              {showCategory && <CategoryBadge category={t.category} />}
              {t.starred && <Star className="size-3.5 fill-current text-warning" />}
              {indicator === "dot" && account && (
                <AccountDot account={account} className="size-2" />
              )}
              {listDate(t.lastMessageAt)}
            </span>
          </div>

          {!compact && (
            <>
              <div className="flex items-center gap-1.5">
                <span
                  className={cn(
                    "truncate text-sm",
                    t.unread ? "font-medium" : "text-foreground/80",
                  )}
                >
                  {t.subject}
                </span>
                {t.attachments.length > 0 && !showChips && (
                  <Paperclip className="size-3.5 shrink-0 text-muted-foreground" />
                )}
                {t.hasInvite && (
                  <CalendarCheck className="size-3.5 shrink-0 text-muted-foreground" />
                )}
              </div>
              {appearance.previewLines > 0 && (
                <p
                  className={cn(
                    "text-sm text-muted-foreground",
                    appearance.previewLines === 1 ? "truncate" : "line-clamp-2",
                  )}
                >
                  {t.snippet}
                </p>
              )}
              {showChips && (
                <div className="mt-1.5 flex items-center gap-1.5 overflow-hidden">
                  {t.attachments.slice(0, 2).map((a, i) => (
                    <AttachmentChip key={i} attachment={a} />
                  ))}
                  {t.attachmentCount > 2 && (
                    <span className="text-2xs text-muted-foreground">+{t.attachmentCount - 2}</span>
                  )}
                </div>
              )}
            </>
          )}
        </div>

        <RowActions thread={t} compact={compact} />
      </div>
    </CategoryMenu>
  );
});

function CategoryBadge({ category }: { category: Category }) {
  const { label, icon: Icon } = CATEGORY_INFO[category];
  return (
    <span title={label} aria-label={label} className="flex text-muted-foreground/70">
      <Icon className="size-3.5" strokeWidth={1.75} />
    </span>
  );
}

const SCOPES: { scope: CategoryScope; label: string }[] = [
  { scope: "message", label: "Solo questo messaggio" },
  { scope: "sender", label: "Sempre per questo mittente" },
  { scope: "domain", label: "Sempre per questo dominio" },
];

/** Right click → "Sposta in Newsletter" → only this message, or always for the sender. */
function CategoryMenu({ thread, children }: { thread: ThreadSummary; children: React.ReactNode }) {
  const client = useQueryClient();
  const move = async (category: Category, scope: CategoryScope) => {
    try {
      const n = await api.mail.setThreadCategory(thread.id, category, scope);
      invalidateMail(client);
      void client.invalidateQueries({ queryKey: mailKeys.rules });
      const where = CATEGORY_INFO[category].label;
      toast.success(
        scope === "message" || n <= 1
          ? `Spostato in ${where}`
          : `${n} conversazioni spostate in ${where}`,
      );
    } catch {
      toast.error("Non è stato possibile cambiare la categoria");
    }
  };
  return (
    <ContextMenu>
      <ContextMenuTrigger asChild>{children}</ContextMenuTrigger>
      <ContextMenuContent className="w-60">
        <ContextMenuLabel className="text-xs text-muted-foreground">Sposta in</ContextMenuLabel>
        {CATEGORY_ORDER.filter((c) => c !== thread.category).map((c) => {
          const { label, icon: Icon } = CATEGORY_INFO[c];
          return (
            <ContextMenuSub key={c}>
              <ContextMenuSubTrigger>
                <Icon className="size-4" strokeWidth={1.75} /> {label}
              </ContextMenuSubTrigger>
              <ContextMenuSubContent className="w-60">
                {SCOPES.map(({ scope, label: l }) => (
                  <ContextMenuItem key={scope} onSelect={() => void move(c, scope)}>
                    {l}
                  </ContextMenuItem>
                ))}
              </ContextMenuSubContent>
            </ContextMenuSub>
          );
        })}
        <ContextMenuSeparator />
        <ContextMenuItem onSelect={later}>
          <Archive className="size-4" strokeWidth={1.75} /> Archivia
        </ContextMenuItem>
        <ContextMenuItem onSelect={later}>
          <Trash2 className="size-4" strokeWidth={1.75} /> Cestina
        </ContextMenuItem>
      </ContextMenuContent>
    </ContextMenu>
  );
}

/** Hover actions. Changing mail on the server arrives in phase 3; until then they explain. */
function RowActions({ thread: t, compact }: { thread: ThreadSummary; compact: boolean }) {
  const actions = [
    { label: "Archivia", icon: Archive, run: later },
    { label: "Cestina", icon: Trash2, run: later },
    {
      label: t.unread ? "Segna come letto" : "Segna come non letto",
      icon: t.unread ? MailOpen : Mail,
      run: later,
    },
    { label: t.starred ? "Togli speciale" : "Speciale", icon: Star, run: later },
  ];
  return (
    <div
      className={cn(
        "absolute right-2 hidden items-center gap-0.5 rounded-lg border bg-island-raised p-0.5 shadow-float group-hover:flex",
        compact ? "top-1/2 -translate-y-1/2" : "top-2",
      )}
    >
      {actions.map(({ label, icon: Icon, run }) => (
        <Tooltip key={label}>
          <TooltipTrigger asChild>
            <button
              aria-label={label}
              onClick={(e) => {
                e.stopPropagation();
                run();
              }}
              className="flex size-7 items-center justify-center rounded-md text-muted-foreground hover:bg-hover hover:text-foreground"
            >
              <Icon className="size-4" strokeWidth={1.75} />
            </button>
          </TooltipTrigger>
          <TooltipContent>{label}</TooltipContent>
        </Tooltip>
      ))}
    </div>
  );
}
