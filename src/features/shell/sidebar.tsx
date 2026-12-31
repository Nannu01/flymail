import { motion } from "motion/react";
import {
  AlarmClock,
  Archive,
  ChevronDown,
  FilePen,
  Folder as FolderIcon,
  Inbox,
  Mails,
  PanelLeftClose,
  PanelLeftOpen,
  Send,
  Settings,
  SquarePen,
  Star,
  Tag,
  Trash2,
  TriangleAlert,
  type LucideIcon,
} from "lucide-react";
import { useState } from "react";

import { AccountBubble } from "@/components/mail/account-mark";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { AgentIndicator } from "@/features/agents/indicator";
import { CalendarSidebar } from "@/features/calendar/calendar-sidebar";
import { startCompose } from "@/features/compose/store";
import { ContactsSidebar } from "@/features/contacts/contacts-sidebar";
import { useAccounts, useFolders, useMailAccounts, useSyncProgress } from "@/features/mail/data";
import { useMail } from "@/features/mail/store";
import type { Account, Folder, FolderRole } from "@/features/mail/types";
import { accountColorCss } from "@/lib/colors";
import { MOD } from "@/lib/platform";
import { useSettings, useSidebarCollapsed, useUpdateSettings } from "@/lib/settings";
import { displayKeys, keysFor } from "@/lib/shortcuts";
import { cn } from "@/lib/utils";

import { SECTIONS } from "./sections";

export const SIDEBAR_WIDE = 232;
/**
 * On macOS 26 the traffic lights are 14 px buttons 23 px apart: with `trafficLightPosition.x`
 * = 22 (tauri.conf.json) they span x = 22…81, centred on 51.5. The island starts at x = 8, so
 * at 88 px its centre (52) sits on theirs, about 14 px from either edge, on the same axis as
 * the icons below. (Measured on a screenshot of the release build; older macOS releases used
 * 20 px spacing.)
 */
export const SIDEBAR_NARROW = 88;

const ROLE_ICON: Record<FolderRole, LucideIcon> = {
  inbox: Inbox,
  snoozed: AlarmClock,
  starred: Star,
  important: Star,
  drafts: FilePen,
  sent: Send,
  all: Mails,
  archive: Archive,
  trash: Trash2,
  spam: TriangleAlert,
  custom: Tag,
};

/** In the unified mailbox each folder has its own color; in an account they all have its. */
const ROLE_COLOR: Partial<Record<FolderRole, string>> = {
  inbox: "text-primary",
  snoozed: "text-later",
  starred: "text-warning",
  important: "text-warning",
  drafts: "text-drafts",
  sent: "text-sent",
  all: "text-everything",
  archive: "text-success",
  spam: "text-destructive",
  trash: "text-destructive",
};

function WithTooltip({
  show,
  label,
  children,
}: {
  show: boolean;
  label: string;
  children: React.ReactElement;
}) {
  if (!show) return children;
  return (
    <Tooltip>
      <TooltipTrigger asChild>{children}</TooltipTrigger>
      <TooltipContent side="right">{label}</TooltipContent>
    </Tooltip>
  );
}

export function Sidebar({ ref }: { ref: React.Ref<HTMLElement> }) {
  const { general } = useSettings();
  const { setAppearance } = useUpdateSettings();
  const collapsed = useSidebarCollapsed();
  const section = useMail((s) => s.section);
  const setSection = useMail((s) => s.setSection);
  const setSettingsOpen = useMail((s) => s.setSettingsOpen);
  const openWizard = useMail((s) => s.openWizard);
  const { accounts } = useMailAccounts();
  const folders = useFolders();
  const folderId = useMail((s) => s.folderId);
  const { custom } = useSettings().shortcuts;
  const composeKey = keysFor("compose", custom)[0];
  const write = () => {
    if (accounts.length === 0) openWizard();
    // From the account being read, if there is one.
    else
      void startCompose({ accountId: folders.find((f) => f.key === folderId)?.accountId ?? null });
  };

  return (
    // Its width is moved by `useSidebarSlide`; what is inside has the final one from the start.
    <nav
      ref={ref}
      aria-label="Navigazione"
      className="absolute inset-y-0 left-0 z-10 w-full overflow-hidden rounded-island border surface shadow-island"
    >
      <div
        key={collapsed ? "narrow" : "wide"}
        className="fade-in flex h-full flex-col"
        style={{ width: (collapsed ? SIDEBAR_NARROW : SIDEBAR_WIDE) - 2 }}
      >
        {/* Drag region: on macOS the traffic lights sit here. */}
        <div
          data-tauri-drag-region
          className="flex h-12 shrink-0 items-start justify-end px-2 pt-2"
        >
          {!collapsed && (
            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon-sm"
                  aria-label="Comprimi barra laterale"
                  onClick={() => setAppearance({ sidebarCollapsed: true })}
                  className="text-muted-foreground"
                >
                  <PanelLeftClose />
                </Button>
              </TooltipTrigger>
              <TooltipContent>
                Comprimi <Kbd>{MOD} \</Kbd>
              </TooltipContent>
            </Tooltip>
          )}
        </div>

        {collapsed && (
          <div className="flex justify-center pb-1">
            <WithTooltip show label="Espandi barra laterale">
              <Button
                variant="ghost"
                size="icon-sm"
                aria-label="Espandi barra laterale"
                onClick={() => setAppearance({ sidebarCollapsed: false })}
                className="text-muted-foreground"
              >
                <PanelLeftOpen />
              </Button>
            </WithTooltip>
          </div>
        )}

        {/* Sections */}
        <div
          role="tablist"
          aria-label="Sezioni"
          className={cn("flex gap-1 px-3", collapsed ? "flex-col items-center px-0" : "")}
        >
          {SECTIONS.filter((s) => s.id !== "home" || general.showHome).map(
            ({ id, label, icon: Icon }) => (
              <WithTooltip key={id} show label={label}>
                <button
                  role="tab"
                  aria-selected={section === id}
                  aria-label={label}
                  onClick={() => setSection(id)}
                  className={cn(
                    "relative flex h-9 flex-1 items-center justify-center gap-2 rounded-lg text-muted-foreground transition-colors hover:bg-hover hover:text-foreground",
                    collapsed && "w-10 flex-none",
                    section === id && "text-foreground",
                  )}
                >
                  {section === id && (
                    <motion.span
                      layoutId={collapsed ? "section-narrow" : "section"}
                      transition={{ type: "spring", duration: 0.4, bounce: 0.18 }}
                      className="absolute inset-0 rounded-lg bg-selection"
                    />
                  )}
                  <Icon
                    className={cn("relative size-[18px]", section === id && "pop")}
                    strokeWidth={1.75}
                  />
                </button>
              </WithTooltip>
            ),
          )}
        </div>

        <div className={cn("px-3 pt-3 pb-2", collapsed && "flex justify-center px-0")}>
          <WithTooltip show={collapsed} label="Scrivi">
            <Button
              className={cn(
                "w-full justify-start gap-2",
                collapsed && "size-10 w-10 justify-center",
              )}
              onClick={write}
              aria-label="Scrivi"
            >
              <SquarePen />
              {!collapsed && (
                <>
                  <span>Scrivi</span>
                  {composeKey && (
                    <Kbd className="ml-auto bg-primary-foreground/15 text-primary-foreground">
                      {displayKeys(composeKey)}
                    </Kbd>
                  )}
                </>
              )}
            </Button>
          </WithTooltip>
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
          {section === "mail" || section === "home" ? (
            collapsed ? (
              <CollapsedMailNav />
            ) : (
              <MailNav />
            )
          ) : (
            !collapsed && (section === "calendar" ? <CalendarSidebar /> : <ContactsSidebar />)
          )}
        </div>

        <AgentIndicator collapsed={collapsed} />

        <div
          className={cn(
            "flex shrink-0 items-center gap-2 border-t px-3 py-2",
            collapsed && "flex-col px-0",
          )}
        >
          {!collapsed && <SyncStatus />}
          <WithTooltip show label="Impostazioni">
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Impostazioni"
              onClick={() => setSettingsOpen(true)}
              className="text-muted-foreground"
            >
              <Settings />
            </Button>
          </WithTooltip>
        </div>
      </div>
    </nav>
  );
}

/** Sync state at the bottom of the sidebar: progress of a first sync, or the account status. */
export function SyncStatus() {
  const { accounts } = useAccounts();
  const progress = useSyncProgress();
  const running = progress.filter((p) => p.total > 0);
  const done = running.reduce((s, p) => s + p.done, 0);
  const total = running.reduce((s, p) => s + p.total, 0);
  const problems = accounts.filter((a) => ["auth_required", "error", "offline"].includes(a.status));
  let dot = "bg-success";
  let text = accounts.length === 0 ? "Nessun account" : "Aggiornato";
  if (total > 0) {
    dot = "bg-primary animate-pulse";
    // First every message, then their texts (reading and searching offline).
    const what = running.every((p) => p.bodies) ? "Testi" : "Posta";
    text = `${what}: ${done.toLocaleString("it-IT")} di ${total.toLocaleString("it-IT")}`;
  } else if (accounts.some((a) => a.status === "syncing")) {
    dot = "bg-primary animate-pulse";
    text = "Sincronizzazione…";
  } else if (problems.length > 0) {
    dot = "bg-warning";
    text =
      problems.length === 1 ? `${problems[0]!.label}: da controllare` : "Account da controllare";
  }
  return (
    <span className="flex min-w-0 flex-1 flex-col gap-1 text-xs text-muted-foreground">
      <span className="flex items-center gap-2">
        <span className={cn("size-1.5 shrink-0 rounded-full", dot)} />
        <span className="truncate">{text}</span>
      </span>
      {total > 0 && (
        <span className="h-0.5 overflow-hidden rounded-full bg-border">
          <span
            className="block h-full bg-primary transition-[width]"
            style={{ width: `${Math.round((done / total) * 100)}%` }}
          />
        </span>
      )}
    </span>
  );
}

function FolderItem({ folder, account }: { folder: Folder; account?: Account }) {
  const active = useMail((s) => s.folderId === folder.key && s.section === "mail");
  const setFolder = useMail((s) => s.setFolder);
  // Labels are Google's: the other accounts have folders.
  const Icon =
    folder.role === "custom" && account && account.provider !== "gmail"
      ? FolderIcon
      : ROLE_ICON[folder.role];
  return (
    <button
      data-goes
      onClick={() => setFolder(folder.key)}
      aria-current={active ? "page" : undefined}
      className={cn(
        "flex h-8 w-full items-center gap-2.5 rounded-lg px-2 text-left text-sm text-foreground/85 transition-colors hover:bg-hover phone:h-11 phone:gap-3.5 phone:px-3",
        account && "pl-7 phone:pl-8",
        active && "bg-selection font-medium text-foreground",
      )}
    >
      <Icon
        className={cn(
          "size-4 shrink-0 transition-colors",
          (!account && ROLE_COLOR[folder.role]) || "text-muted-foreground",
        )}
        strokeWidth={active ? 2.25 : 1.75}
        style={
          active && account
            ? { color: accountColorCss(account.color) }
            : folder.color
              ? { color: folder.color }
              : undefined
        }
      />
      <span className="min-w-0 flex-1 truncate">{folder.name}</span>
      {(folder.role === "snoozed" || (folder.role === "drafts" && folder.total > 0)) && (
        <span className="text-xs text-muted-foreground tabular">{folder.total}</span>
      )}
      {folder.unread > 0 && (
        <span key={folder.unread} className="pop text-xs font-medium text-muted-foreground tabular">
          {folder.unread > 999 ? "999+" : folder.unread}
        </span>
      )}
    </button>
  );
}

export function MailNav() {
  const folders = useFolders();
  const { accounts } = useMailAccounts();
  const [open, setOpen] = useState<Record<string, boolean>>({});
  const unified = folders.filter((f) => f.accountId === null);

  return (
    <div className="flex flex-col gap-3">
      <div>
        <div className="px-2 pb-1 text-2xs font-medium tracking-wide text-muted-foreground uppercase">
          Posta unificata
        </div>
        {unified.map((f) => (
          <FolderItem key={f.key} folder={f} />
        ))}
      </div>
      {accounts.map((account) => {
        const isOpen = open[account.id] ?? true;
        return (
          <div key={account.id}>
            <button
              onClick={() => setOpen((o) => ({ ...o, [account.id]: !isOpen }))}
              aria-expanded={isOpen}
              className="group flex h-7 phone:h-10 w-full items-center gap-2 rounded-lg px-2 text-left text-xs font-medium text-muted-foreground hover:text-foreground"
            >
              <AccountBubble account={account} size={18} />
              <span className="truncate">{account.label}</span>
              {account.legacy && (
                <span
                  className="rounded-full px-1.5 text-[10px] leading-4 font-semibold"
                  style={{
                    color: "var(--warning-text)",
                    background: "color-mix(in oklch, var(--warning) 16%, transparent)",
                  }}
                  title="Modalità compatibilità legacy attiva"
                >
                  Legacy
                </span>
              )}
              <ChevronDown
                className={cn(
                  "ml-auto size-3.5 opacity-0 transition group-hover:opacity-100 phone:opacity-100",
                  !isOpen && "-rotate-90",
                )}
              />
            </button>
            {isOpen &&
              folders
                .filter((f) => f.accountId === account.id)
                .map((f) => <FolderItem key={f.key} folder={f} account={account} />)}
          </div>
        );
      })}
    </div>
  );
}

function CollapsedMailNav() {
  const folders = useFolders();
  const { accounts } = useMailAccounts();
  const folderId = useMail((s) => s.folderId);
  const setFolder = useMail((s) => s.setFolder);
  const unifiedInbox = folders.find((f) => f.key === "all:inbox");

  return (
    <div className="flex flex-col items-center gap-1.5 pt-1">
      <WithTooltip show label="Posta in arrivo unificata">
        <button
          aria-label="Posta in arrivo unificata"
          onClick={() => setFolder("all:inbox")}
          className={cn(
            "relative flex size-10 items-center justify-center rounded-lg text-primary hover:bg-hover",
            folderId === "all:inbox" && "bg-selection",
          )}
        >
          <Inbox className="size-[18px]" strokeWidth={1.75} />
          {!!unifiedInbox?.unread && <Badge count={unifiedInbox.unread} />}
        </button>
      </WithTooltip>
      <div className="my-1 h-px w-8 bg-border" />
      {accounts.map((account) => {
        const inbox = folders.find((f) => f.accountId === account.id && f.role === "inbox");
        return (
          <WithTooltip key={account.id} show label={`${account.label} · ${account.email}`}>
            <button
              aria-label={`Posta in arrivo di ${account.label}`}
              onClick={() => inbox && setFolder(inbox.key)}
              style={{ "--ring-color": accountColorCss(account.color) } as React.CSSProperties}
              className={cn(
                "relative flex size-10 items-center justify-center rounded-lg hover:bg-hover",
                inbox &&
                  folderId === inbox.key &&
                  "bg-selection shadow-[inset_0_0_0_2px_var(--ring-color)]",
              )}
            >
              <AccountBubble account={account} />
              {!!inbox?.unread && <Badge count={inbox.unread} />}
            </button>
          </WithTooltip>
        );
      })}
    </div>
  );
}

function Badge({ count }: { count: number }) {
  return (
    <span className="absolute -top-0.5 -right-0.5 min-w-4 rounded-full bg-primary px-1 text-center text-[10px] leading-4 font-semibold text-primary-foreground tabular">
      {count > 99 ? "99+" : count}
    </span>
  );
}
