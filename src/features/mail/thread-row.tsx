import {
  AlarmClock,
  AlarmClockOff,
  Archive,
  CalendarCheck,
  Check,
  FolderInput,
  Inbox,
  Mail,
  MailOpen,
  OctagonAlert,
  Paperclip,
  Star,
  Tag,
  Trash2,
  type LucideIcon,
} from "lucide-react";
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
import { isPhone } from "@/lib/platform";
import type { Appearance, Gestures } from "@/lib/settings-model";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";
import { useQueryClient } from "@tanstack/react-query";

import { openDraftMessage } from "@/features/compose/store";

import { offered, useMailActions } from "./actions";
import { invalidateMail, mailKeys } from "./data";
import { listController } from "./list-controller";
import { snoozeWhen } from "./snooze";
import { useMail } from "./store";
import { CATEGORY_INFO, CATEGORY_ORDER } from "./categories";
import { SwipeRow } from "./swipe-row";
import { TONE, type Tone } from "./tones";
import type { Account, Category, FolderRole, ThreadSummary } from "./types";

/** In the Drafts folder a click goes on writing. */
async function openThreadDraft(threadId: number) {
  const { messages } = await api.mail.thread(threadId);
  const draft = messages.findLast((m) => m.isDraft);
  if (draft) await openDraftMessage(draft.id);
}

const HOLD_MS = 420;

/** A finger that stays in place. The click at its end is not a choice. */
function hold(run: () => void) {
  return {
    onContextMenu: (e: React.MouseEvent) => e.preventDefault(),
    onPointerDown: (e: React.PointerEvent<HTMLElement>) => {
      if (!e.isPrimary) return;
      const el = e.currentTarget;
      const from = { x: e.clientX, y: e.clientY };
      const timer = setTimeout(() => {
        stop();
        run();
        const swallow = (c: MouseEvent) => {
          c.stopPropagation();
          c.preventDefault();
        };
        el.addEventListener("click", swallow, { capture: true, once: true });
        window.addEventListener(
          "pointerup",
          () => setTimeout(() => el.removeEventListener("click", swallow, true), 60),
          { once: true },
        );
      }, HOLD_MS);
      const move = (m: PointerEvent) => {
        if (Math.hypot(m.clientX - from.x, m.clientY - from.y) > 9) stop();
      };
      const stop = () => {
        clearTimeout(timer);
        window.removeEventListener("pointermove", move);
        window.removeEventListener("pointerup", stop);
        window.removeEventListener("pointercancel", stop);
      };
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", stop);
      window.addEventListener("pointercancel", stop);
    },
  };
}

/** Mod+click adds one conversation to the selection, Shift+click everything in between. */
function pick(e: React.MouseEvent, id: number, open: () => void) {
  const mail = useMail.getState();
  if (isPhone && mail.checked.size > 0) {
    mail.toggleChecked(id);
    return;
  }
  if (e.metaKey || e.ctrlKey) {
    // The open conversation is part of the selection the user is making.
    if (mail.checked.size === 0 && mail.selectedId !== null && mail.selectedId !== id)
      mail.setChecked([mail.selectedId]);
    mail.toggleChecked(id);
    return;
  }
  if (e.shiftKey) {
    const ids = listController.current?.ids() ?? [];
    const [a, b] = [ids.indexOf(mail.anchor ?? id), ids.indexOf(id)];
    if (a >= 0 && b >= 0)
      mail.setChecked(new Set([...mail.checked, ...ids.slice(Math.min(a, b), Math.max(a, b) + 1)]));
    return;
  }
  if (mail.checked.size > 0) mail.setChecked([], null);
  open();
}

export const ThreadRow = memo(function ThreadRow({
  thread: t,
  account,
  selected,
  showAccount,
  appearance,
  gestures,
  role,
  showCategory = false,
}: {
  thread: ThreadSummary;
  account: Account | undefined;
  selected: boolean;
  showAccount: boolean;
  appearance: Appearance;
  gestures: Gestures;
  /** Role of the open folder: it changes the actions offered. */
  role: FolderRole;
  /** Classic layout and search results: the category as a small badge. */
  showCategory?: boolean;
}) {
  const select = useMail((s) => s.select);
  const checked = useMail((s) => s.checked.has(t.id));
  const checking = useMail((s) => s.checked.size > 0);
  const leaving = useMail((s) => s.leaving.has(t.id));
  const actions = useMailActions();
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
    <SwipeRow
      thread={t}
      gestures={gestures}
      leavesOnArchive={role === "inbox" || role === "snoozed"}
      onSwipe={(thread, a) => void actions.swipe(thread, a)}
    >
      <CategoryMenu thread={t} role={role}>
        <div
          id={`thread-${t.id}`}
          data-thread-id={t.id}
          role="option"
          aria-selected={selected || checked}
          aria-keyshortcuts="X"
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
          {...(isPhone && hold(() => useMail.getState().toggleChecked(t.id)))}
          onClick={(e) => {
            // Not for clicks in the context menu, which bubble here through its portal.
            if (e.currentTarget.contains(e.target as Node))
              pick(e, t.id, () => {
                select(t.id);
                if (role === "drafts") void openThreadDraft(t.id);
              });
          }}
          className={cn(
            "group relative flex h-full cursor-default gap-3 rounded-[10px] px-3 transition-[background-color,opacity,translate] duration-150",
            compact ? "items-center" : "py-2.5",
            checked || (selected && !checking) ? "bg-selection" : "hover:bg-hover",
            leaving && "-translate-x-6 opacity-0",
          )}
        >
          {indicator === "stripe" && (
            <span
              aria-hidden
              className="absolute top-2 bottom-2 left-0.5 w-1 rounded-full"
              style={{ background: accountColor }}
            />
          )}

          {(checking || appearance.showAvatars) && (
            <div className={cn("relative", !compact && "pt-0.5")}>
              {checking && (
                <button
                  role="checkbox"
                  aria-checked={checked}
                  aria-label={`Seleziona ${t.subject}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    useMail.getState().toggleChecked(t.id);
                  }}
                  className={cn(
                    "flex items-center justify-center rounded-full border-2",
                    compact ? "size-6" : "size-9",
                    checked
                      ? "border-primary bg-primary text-primary-foreground"
                      : "border-border hover:border-primary/60",
                  )}
                >
                  {checked && <Check className="size-4" strokeWidth={3} />}
                </button>
              )}
              {!checking && (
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
              )}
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
                  <span className={cn(t.unread && "text-foreground")}>{t.subject}</span> —{" "}
                  {t.snippet}
                </span>
              )}
              <span className="ml-auto flex shrink-0 items-center gap-1.5 pl-2 text-xs text-muted-foreground tabular group-hover:invisible">
                {showCategory && <CategoryBadge category={t.category} />}
                {t.starred && <Star className="size-3.5 fill-current text-warning" />}
                {indicator === "dot" && account && (
                  <AccountDot account={account} className="size-2" />
                )}
                {t.snoozedUntil !== null && (
                  <AlarmClock aria-label="Promemoria" className="size-3.5 text-primary" />
                )}
                {t.snoozedUntil !== null && !t.reminded
                  ? snoozeWhen(t.snoozedUntil)
                  : listDate(t.lastMessageAt)}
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
                      <span className="text-2xs text-muted-foreground">
                        +{t.attachmentCount - 2}
                      </span>
                    )}
                  </div>
                )}
              </>
            )}
          </div>

          {!checking && <RowActions thread={t} compact={compact} role={role} />}
        </div>
      </CategoryMenu>
    </SwipeRow>
  );
});

function CategoryBadge({ category }: { category: Category }) {
  const { label, icon: Icon, tone } = CATEGORY_INFO[category];
  return (
    <span title={label} role="img" aria-label={label} className={cn("flex", tone)}>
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
function CategoryMenu({
  thread,
  role,
  children,
}: {
  thread: ThreadSummary;
  role: FolderRole;
  children: React.ReactNode;
}) {
  const client = useQueryClient();
  const actions = useMailActions();
  const setPicker = useMail((s) => s.setPicker);
  // Right click on a selected conversation acts on the whole selection.
  const targets = () => {
    const { checked } = useMail.getState();
    return checked.has(thread.id) ? [...checked] : [thread.id];
  };
  const away = role === "trash" || role === "spam";
  const can = offered(role);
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
  // On a phone holding a conversation selects it, and the actions are in the bar on top.
  if (isPhone) return children;
  return (
    <ContextMenu>
      <ContextMenuTrigger asChild>{children}</ContextMenuTrigger>
      <ContextMenuContent className="w-60">
        <ContextMenuLabel className="text-xs text-muted-foreground">Categoria</ContextMenuLabel>
        {CATEGORY_ORDER.filter((c) => c !== thread.category).map((c) => {
          const { label, icon: Icon, tone } = CATEGORY_INFO[c];
          return (
            <ContextMenuSub key={c}>
              <ContextMenuSubTrigger>
                <Icon className={cn("size-4", tone)} strokeWidth={1.75} /> {label}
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
        {away ? (
          <ContextMenuItem onSelect={() => void actions.run(targets(), { kind: "toInbox" })}>
            <Inbox className="size-4" strokeWidth={1.75} />
            {role === "spam" ? "Non è spam" : "Riporta in arrivo"}
          </ContextMenuItem>
        ) : (
          can.archive && (
            <ContextMenuItem onSelect={() => void actions.run(targets(), { kind: "archive" })}>
              <Archive className="size-4" strokeWidth={1.75} /> Archivia
            </ContextMenuItem>
          )
        )}
        {role !== "trash" && (
          <ContextMenuItem onSelect={() => void actions.run(targets(), { kind: "trash" })}>
            <Trash2 className="size-4" strokeWidth={1.75} /> Cestina
          </ContextMenuItem>
        )}
        {can.snooze && (
          <ContextMenuItem onSelect={() => setPicker({ kind: "snooze", threads: targets() })}>
            <AlarmClock className="size-4" strokeWidth={1.75} /> Ricorda dopo…
          </ContextMenuItem>
        )}
        {thread.snoozedUntil !== null && (
          <ContextMenuItem onSelect={() => void actions.unsnooze([thread.id])}>
            <AlarmClockOff className="size-4" strokeWidth={1.75} /> Togli il promemoria
          </ContextMenuItem>
        )}
        <ContextMenuItem
          onSelect={() => void actions.run(targets(), { kind: thread.unread ? "read" : "unread" })}
        >
          {thread.unread ? (
            <MailOpen className="size-4" strokeWidth={1.75} />
          ) : (
            <Mail className="size-4" strokeWidth={1.75} />
          )}
          {thread.unread ? "Segna come letto" : "Segna come non letto"}
        </ContextMenuItem>
        <ContextMenuItem
          onSelect={() => void actions.run(targets(), { kind: thread.starred ? "unstar" : "star" })}
        >
          <Star className="size-4" strokeWidth={1.75} />
          {thread.starred ? "Togli speciale" : "Speciale"}
        </ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem onSelect={() => setPicker({ kind: "move", threads: targets() })}>
          <FolderInput className="size-4" strokeWidth={1.75} /> Sposta in…
        </ContextMenuItem>
        <ContextMenuItem onSelect={() => setPicker({ kind: "label", threads: targets() })}>
          <Tag className="size-4" strokeWidth={1.75} /> Etichetta…
        </ContextMenuItem>
        {can.spam && (
          <ContextMenuItem onSelect={() => void actions.run(targets(), { kind: "spam" })}>
            <OctagonAlert className="size-4" strokeWidth={1.75} /> Segnala come spam
          </ContextMenuItem>
        )}
      </ContextMenuContent>
    </ContextMenu>
  );
}

/** Hover actions. */
function RowActions({
  thread: t,
  compact,
  role,
}: {
  thread: ThreadSummary;
  compact: boolean;
  role: FolderRole;
}) {
  const mail = useMailActions();
  const setPicker = useMail((s) => s.setPicker);
  const away = role === "trash" || role === "spam";
  const can = offered(role);
  const actions: { label: string; icon: LucideIcon; tone: Tone; run: () => void }[] = [
    away && {
      label: "Riporta in arrivo",
      icon: Inbox,
      tone: "primary" as const,
      run: () => void mail.run([t.id], { kind: "toInbox" }),
    },
    can.archive && {
      label: "Archivia",
      icon: Archive,
      tone: "success" as const,
      run: () => void mail.run([t.id], { kind: "archive" }),
    },
    role !== "trash" && {
      label: "Cestina",
      icon: Trash2,
      tone: "destructive" as const,
      run: () => void mail.run([t.id], { kind: "trash" }),
    },
    can.snooze && {
      label: "Ricorda dopo…",
      icon: AlarmClock,
      tone: "later" as const,
      run: () => setPicker({ kind: "snooze", threads: [t.id] }),
    },
    {
      label: t.unread ? "Segna come letto" : "Segna come non letto",
      icon: t.unread ? MailOpen : Mail,
      tone: "primary" as const,
      run: () => void mail.toggleRead(t),
    },
    {
      label: t.starred ? "Togli speciale" : "Speciale",
      icon: Star,
      tone: "warning" as const,
      run: () => void mail.toggleStar(t),
    },
  ].filter((a) => a !== false);
  return (
    <div
      className={cn(
        "absolute right-2 hidden items-center gap-0.5 rounded-lg border bg-island-raised p-0.5 shadow-float group-hover:flex",
        compact ? "top-1/2 -translate-y-1/2" : "top-2",
      )}
    >
      {actions.map(({ label, icon: Icon, tone, run }) => (
        <Tooltip key={label}>
          <TooltipTrigger asChild>
            <button
              aria-label={label}
              onClick={(e) => {
                e.stopPropagation();
                run();
              }}
              className={cn(
                "flex size-7 items-center justify-center rounded-md text-muted-foreground transition-colors",
                TONE[tone],
              )}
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
