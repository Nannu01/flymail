import { motion } from "motion/react";
import {
  Archive,
  BookUser,
  CalendarDays,
  ChevronDown,
  FilePen,
  Inbox,
  Mail,
  PanelLeftClose,
  PanelLeftOpen,
  Send,
  Settings,
  SquarePen,
  Star,
  Trash2,
  TriangleAlert,
  type LucideIcon,
} from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { AccountBubble, AccountDot } from "@/components/mail/account-mark";
import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { accounts, useFolders, useMail, type Section } from "@/features/mail/store";
import type { Folder, FolderRole } from "@/features/mail/types";
import { MOD } from "@/lib/platform";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import { cn } from "@/lib/utils";

export const SIDEBAR_WIDE = 232;
/**
 * On macOS 26 the traffic lights are 14 px buttons 23 px apart: with `trafficLightPosition.x`
 * = 22 (tauri.conf.json) they span x = 22…81, centred on 51.5. The island starts at x = 8, so
 * at 88 px its centre (52) sits on theirs, about 14 px from either edge, on the same axis as
 * the icons below. (Measured on a screenshot of the release build; older macOS releases used
 * 20 px spacing.)
 */
export const SIDEBAR_NARROW = 88;

const ROLE_ICON: Record<FolderRole | "custom", LucideIcon> = {
  inbox: Inbox,
  starred: Star,
  drafts: FilePen,
  sent: Send,
  archive: Archive,
  trash: Trash2,
  spam: TriangleAlert,
  custom: Inbox,
};

const SECTIONS: { id: Section; label: string; icon: LucideIcon }[] = [
  { id: "mail", label: "Posta", icon: Mail },
  { id: "calendar", label: "Calendario", icon: CalendarDays },
  { id: "contacts", label: "Contatti", icon: BookUser },
];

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

export function Sidebar() {
  const { appearance } = useSettings();
  const { setAppearance } = useUpdateSettings();
  const collapsed = appearance.sidebarCollapsed;
  const section = useMail((s) => s.section);
  const setSection = useMail((s) => s.setSection);
  const setSettingsOpen = useMail((s) => s.setSettingsOpen);

  return (
    <motion.nav
      aria-label="Navigazione"
      className="flex h-full shrink-0 flex-col overflow-hidden rounded-island border bg-island shadow-island"
      initial={false}
      animate={{ width: collapsed ? SIDEBAR_NARROW : SIDEBAR_WIDE }}
      transition={{ type: "spring", stiffness: 420, damping: 38 }}
    >
      {/* Drag region: on macOS the traffic lights sit here. */}
      <div data-tauri-drag-region className="flex h-12 shrink-0 items-start justify-end px-2 pt-2">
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
        {SECTIONS.map(({ id, label, icon: Icon }) => (
          <WithTooltip key={id} show label={label}>
            <button
              role="tab"
              aria-selected={section === id}
              aria-label={label}
              onClick={() => setSection(id)}
              className={cn(
                "flex h-9 flex-1 items-center justify-center gap-2 rounded-lg text-muted-foreground transition-colors hover:bg-hover hover:text-foreground",
                collapsed && "w-10 flex-none",
                section === id && "bg-selection text-foreground",
              )}
            >
              <Icon className="size-[18px]" strokeWidth={1.75} />
            </button>
          </WithTooltip>
        ))}
      </div>

      <div className={cn("px-3 pt-3 pb-2", collapsed && "flex justify-center px-0")}>
        <WithTooltip show={collapsed} label="Scrivi">
          <Button
            className={cn("w-full justify-start gap-2", collapsed && "size-10 w-10 justify-center")}
            onClick={() => toast("La composizione arriva nella fase 3")}
            aria-label="Scrivi"
          >
            <SquarePen />
            {!collapsed && (
              <>
                <span>Scrivi</span>
                <Kbd className="ml-auto bg-primary-foreground/15 text-primary-foreground">C</Kbd>
              </>
            )}
          </Button>
        </WithTooltip>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
        {section === "mail" ? (
          collapsed ? (
            <CollapsedMailNav />
          ) : (
            <MailNav />
          )
        ) : (
          !collapsed && (
            <p className="px-2 pt-2 text-xs text-muted-foreground">
              {section === "calendar"
                ? "I calendari compariranno qui nella fase 5."
                : "Le rubriche compariranno qui nella fase 5."}
            </p>
          )
        )}
      </div>

      <div
        className={cn(
          "flex shrink-0 items-center gap-2 border-t px-3 py-2",
          collapsed && "flex-col px-0",
        )}
      >
        {!collapsed && (
          <span className="flex min-w-0 flex-1 items-center gap-2 text-xs text-muted-foreground">
            <span className="size-1.5 shrink-0 rounded-full bg-success" />
            <span className="truncate">Dati di prova</span>
          </span>
        )}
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
    </motion.nav>
  );
}

function FolderItem({ folder, indent = false }: { folder: Folder; indent?: boolean }) {
  const active = useMail((s) => s.folderId === folder.id && s.section === "mail");
  const setFolder = useMail((s) => s.setFolder);
  const Icon = ROLE_ICON[folder.role];
  return (
    <button
      onClick={() => setFolder(folder.id)}
      aria-current={active ? "page" : undefined}
      className={cn(
        "flex h-8 w-full items-center gap-2.5 rounded-lg px-2 text-left text-sm text-foreground/85 transition-colors hover:bg-hover",
        indent && "pl-7",
        active && "bg-selection font-medium text-foreground",
      )}
    >
      <Icon className="size-4 shrink-0 text-muted-foreground" strokeWidth={1.75} />
      <span className="min-w-0 flex-1 truncate">{folder.name}</span>
      {folder.unread > 0 && (
        <span className="text-xs font-medium text-muted-foreground tabular">
          {folder.unread > 999 ? "999+" : folder.unread}
        </span>
      )}
    </button>
  );
}

function MailNav() {
  const folders = useFolders();
  const [open, setOpen] = useState<Record<string, boolean>>({});
  const unified = folders.filter((f) => f.accountId === null);

  return (
    <div className="flex flex-col gap-3">
      <div>
        <div className="px-2 pb-1 text-2xs font-medium tracking-wide text-muted-foreground uppercase">
          Posta unificata
        </div>
        {unified.map((f) => (
          <FolderItem key={f.id} folder={f} />
        ))}
      </div>
      {accounts.map((account) => {
        const isOpen = open[account.id] ?? true;
        return (
          <div key={account.id}>
            <button
              onClick={() => setOpen((o) => ({ ...o, [account.id]: !isOpen }))}
              aria-expanded={isOpen}
              className="group flex h-7 w-full items-center gap-2 rounded-lg px-2 text-left text-xs font-medium text-muted-foreground hover:text-foreground"
            >
              <AccountDot account={account} />
              <span className="truncate">{account.label}</span>
              {account.legacy && (
                <span
                  className="rounded-full px-1.5 text-[10px] leading-4 font-semibold"
                  style={{
                    color: "var(--warning)",
                    background: "color-mix(in oklch, var(--warning) 16%, transparent)",
                  }}
                  title="Modalità compatibilità legacy attiva"
                >
                  Legacy
                </span>
              )}
              <ChevronDown
                className={cn(
                  "ml-auto size-3.5 opacity-0 transition group-hover:opacity-100",
                  !isOpen && "-rotate-90",
                )}
              />
            </button>
            {isOpen &&
              folders
                .filter((f) => f.accountId === account.id)
                .map((f) => <FolderItem key={f.id} folder={f} indent />)}
          </div>
        );
      })}
    </div>
  );
}

function CollapsedMailNav() {
  const folders = useFolders();
  const folderId = useMail((s) => s.folderId);
  const setFolder = useMail((s) => s.setFolder);
  const unifiedInbox = folders.find((f) => f.id === "all:inbox");

  return (
    <div className="flex flex-col items-center gap-1.5 pt-1">
      <WithTooltip show label="Posta in arrivo unificata">
        <button
          aria-label="Posta in arrivo unificata"
          onClick={() => setFolder("all:inbox")}
          className={cn(
            "relative flex size-10 items-center justify-center rounded-lg text-muted-foreground hover:bg-hover hover:text-foreground",
            folderId === "all:inbox" && "bg-selection text-foreground",
          )}
        >
          <Inbox className="size-[18px]" strokeWidth={1.75} />
          {!!unifiedInbox?.unread && <Badge count={unifiedInbox.unread} />}
        </button>
      </WithTooltip>
      <div className="my-1 h-px w-8 bg-border" />
      {accounts.map((account) => {
        const inbox = folders.find((f) => f.id === `${account.id}:inbox`);
        return (
          <WithTooltip key={account.id} show label={`${account.label} · ${account.email}`}>
            <button
              aria-label={`Posta in arrivo di ${account.label}`}
              onClick={() => setFolder(`${account.id}:inbox`)}
              className={cn(
                "relative flex size-10 items-center justify-center rounded-lg hover:bg-hover",
                folderId === `${account.id}:inbox` && "bg-selection",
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
