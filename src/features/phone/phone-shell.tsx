/** The whole app on a phone: one screen at a time, sections at the bottom, the rest in a side
 * menu (docs/UI_SPEC.md §19). */
import { CalendarPlus, Settings, SquarePen, UserPlus } from "lucide-react";
import { useQueryClient } from "@tanstack/react-query";
import { motion } from "motion/react";
import { useEffect } from "react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogDescription, DialogPortal, DialogTitle } from "@/components/ui/dialog";
import { Veil } from "@/components/ui/veil";
import { AccountWizard } from "@/features/accounts/account-wizard";
import { AssistantButton } from "@/features/ai/assistant";
import { CalendarSidebar } from "@/features/calendar/calendar-sidebar";
import { CalendarSection } from "@/features/calendar/calendar-view";
import { useCalendars } from "@/features/calendar/data";
import { newEventAt } from "@/features/calendar/navigate";
import { useNow } from "@/features/calendar/now";
import { ScopeDialog } from "@/features/calendar/scope-dialog";
import { useCalendar } from "@/features/calendar/store";
import { Commander } from "@/features/command/commander";
import { ComposeLayer } from "@/features/compose/compose-layer";
import { startCompose } from "@/features/compose/store";
import { ContactsSidebar } from "@/features/contacts/contacts-sidebar";
import { ContactsSection } from "@/features/contacts/contacts-view";
import { useBooks, useContactsUi } from "@/features/contacts/data";
import { finishPairing } from "@/features/devices/pairing";
import { Backdrop } from "@/features/home/backdrop";
import { momentOf } from "@/features/home/greeting";
import { HomeSection } from "@/features/home/home-view";
import { ConfirmBulk } from "@/features/mail/confirm-bulk";
import { useFolders, useMailAccounts } from "@/features/mail/data";
import { PickerDialog } from "@/features/mail/picker";
import { Reader } from "@/features/mail/reader";
import { useMail } from "@/features/mail/store";
import { UnsubscribeDialog } from "@/features/mail/unsubscribe";
import { ThreadList } from "@/features/mail/thread-list";
import { SettingsDialog } from "@/features/settings/settings-dialog";
import { SECTIONS } from "@/features/shell/sections";
import { MailNav, SyncStatus } from "@/features/shell/sidebar";
import { useShell } from "@/features/shell/use-shell";
import { useBack, usePhone } from "@/lib/phone";
import { useSettings } from "@/lib/settings";
import { useEffectiveTheme } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { Dialog as DialogPrimitive } from "radix-ui";

import { PhonePage } from "./page";
import { useShared } from "./shared";
import { usePhoneUi } from "./store";

export function PhoneShell() {
  useShell();
  usePhone();
  useShared();
  usePairing();
  const section = useMail((s) => s.section);
  const setSection = useMail((s) => s.setSection);
  const { home, general } = useSettings();
  const theme = useEffectiveTheme();
  const now = useNow();

  const start = general.showHome && general.start === "home" ? "home" : "mail";
  useBack(section !== start, () => setSection(start));

  return (
    <div
      data-everywhere={home.everywhere ? "" : undefined}
      className="relative isolate flex h-full flex-col overflow-clip bg-canvas"
    >
      {home.everywhere && (
        <Backdrop
          id={home[theme]}
          theme={theme}
          moment={momentOf(now)}
          alive={section === "home"}
          soft={home.blur && section !== "home"}
          className="-z-10"
        />
      )}
      <main className="relative min-h-0 flex-1 pr-[var(--inset-right)] pl-[var(--inset-left)]">
        <div key={section} className="come-in h-full">
          {section === "mail" && <ThreadList />}
          {section === "home" && <HomeSection />}
          {section === "calendar" && <CalendarSection />}
          {section === "contacts" && <ContactsSection />}
        </div>
        <AssistantButton />
        <NewButton />
      </main>
      <Sections />
      <ReaderPage />
      <ComposeLayer />
      <SideMenu />
      <PickerDialog />
      <ConfirmBulk />
      <UnsubscribeDialog />
      <ScopeDialog />
      <Commander />
      <SettingsDialog />
      <AccountWizard />
    </div>
  );
}

/** Android may have closed the app while the user was signing in. */
function usePairing() {
  const client = useQueryClient();
  const some = useMailAccounts().accounts.length > 0;
  useEffect(() => {
    if (some) void finishPairing(client);
  }, [client, some]);
}

/** What the back gesture undoes in the list, and the conversation over it. */
function ReaderPage() {
  const mail = useMail();
  const fromHome = usePhoneUi((s) => s.fromHome);
  const setFromHome = usePhoneUi((s) => s.setFromHome);
  const here = mail.section === "mail";
  useBack(here && mail.folderId !== "all:inbox", () => mail.setFolder("all:inbox"));
  useBack(here && mail.category !== null, () => mail.setCategory(null));
  useBack(here && mail.search !== null, () => mail.setSearch(null));
  useBack(here && mail.checked.size > 0, () => mail.setChecked([], null));

  const reading = here && mail.selectedId !== null;
  const back = () => {
    mail.select(null);
    if (fromHome) mail.setSection("home");
  };
  useEffect(() => {
    if (!reading) setFromHome(false);
  }, [reading, setFromHome]);
  return (
    <PhonePage open={reading} onBack={back}>
      <Reader onBack={back} />
    </PhonePage>
  );
}

/** The Home on the right, where the thumb is; on a computer it is the first. */
const TABS = [
  ...SECTIONS.filter((s) => s.id !== "home"),
  ...SECTIONS.filter((s) => s.id === "home"),
];

function Sections() {
  const section = useMail((s) => s.section);
  const setSection = useMail((s) => s.setSection);
  const setFolder = useMail((s) => s.setFolder);
  const { general } = useSettings();
  const unread = useFolders().find((f) => f.key === "all:inbox")?.unread ?? 0;
  return (
    <nav
      aria-label="Sezioni"
      className="surface flex shrink-0 border-t pr-[var(--inset-right)] pb-[var(--inset-bottom)] pl-[var(--inset-left)]"
    >
      {TABS.filter((s) => s.id !== "home" || general.showHome).map(({ id, label, icon: Icon }) => (
        <button
          key={id}
          aria-current={section === id ? "page" : undefined}
          onClick={() => {
            // Once more on the same one: back to its beginning.
            if (id === "mail" && section === "mail") setFolder("all:inbox");
            else setSection(id);
          }}
          className={cn(
            "flex h-15 min-w-0 flex-1 flex-col items-center justify-center gap-0.5 text-2xs font-medium text-muted-foreground",
            section === id && "text-foreground",
          )}
        >
          <span
            className={cn(
              "relative flex h-7 w-14 items-center justify-center rounded-full transition-colors",
              section === id && "text-primary",
            )}
          >
            {section === id && <Here className="rounded-full" />}
            <Icon
              className={cn("relative size-5", section === id && "pop")}
              strokeWidth={section === id ? 2.1 : 1.75}
            />
            {id === "mail" && unread > 0 && (
              <span
                key={unread}
                className="pop absolute top-0 left-7.5 min-w-4 rounded-full bg-primary px-1 text-center text-[10px] leading-4 font-semibold text-primary-foreground tabular"
              >
                {unread > 99 ? "99+" : unread}
              </span>
            )}
          </span>
          {label}
        </button>
      ))}
    </nav>
  );
}

/** Slides from the section left to the one chosen. */
function Here({ className }: { className: string }) {
  return (
    <motion.span
      layoutId="section"
      transition={{ type: "spring", duration: 0.45, bounce: 0.2 }}
      className={cn("absolute inset-0 bg-selection", className)}
    />
  );
}

/** Writes a message, or adds what the section holds. */
function NewButton() {
  const section = useMail((s) => s.section);
  const checking = useMail((s) => s.checked.size > 0);
  const folderId = useMail((s) => s.folderId);
  const openWizard = useMail((s) => s.openWizard);
  const { accounts } = useMailAccounts();
  const folders = useFolders();
  const { calendars } = useCalendars();
  const books = useBooks();
  const prefs = useSettings().calendar;

  const write = {
    label: "Scrivi",
    icon: SquarePen,
    run: () =>
      accounts.length === 0
        ? openWizard()
        : void startCompose({
            accountId: folders.find((f) => f.key === folderId)?.accountId ?? null,
          }),
  };
  const action =
    section === "calendar"
      ? calendars.some((c) => !c.readOnly) && {
          label: "Nuovo evento",
          icon: CalendarPlus,
          run: () => {
            const { day, startNew } = useCalendar.getState();
            startNew(newEventAt(day, prefs));
          },
        }
      : section === "contacts"
        ? books.some((b) => !b.readOnly) && {
            label: "Nuovo contatto",
            icon: UserPlus,
            run: () => useContactsUi.getState().edit({ id: null }),
          }
        : write;
  if (!action || checking) return null;
  const Icon = action.icon;
  return (
    <button
      aria-label={action.label}
      onClick={action.run}
      className="absolute right-4 bottom-4 z-10 flex size-14 items-center justify-center rounded-2xl bg-primary text-primary-foreground shadow-float transition-transform active:scale-95"
    >
      <Icon key={section} className="pop size-6" strokeWidth={1.9} />
    </button>
  );
}

/** How long the settings take to cover the screen (`sheet-in` in globals.css). */
const COVERED_MS = 260;

/** Not modal: see `Veil`. */
function SideMenu() {
  const open = usePhoneUi((s) => s.menu);
  const setOpen = usePhoneUi((s) => s.setMenu);
  const section = useMail((s) => s.section);
  const setSettingsOpen = useMail((s) => s.setSettingsOpen);
  return (
    <Dialog modal={false} open={open} onOpenChange={setOpen}>
      <Veil open={open} />
      <DialogPortal>
        <DialogPrimitive.Content
          className="fixed inset-y-0 left-0 z-50 flex w-[min(20rem,86vw)] flex-col rounded-r-2xl bg-island pt-[var(--inset-top)] pb-[var(--inset-bottom)] pl-[var(--inset-left)] shadow-lg duration-200 outline-none data-[state=closed]:animate-out data-[state=closed]:slide-out-to-left data-[state=open]:animate-in data-[state=open]:slide-in-from-left"
          aria-modal
          onOpenAutoFocus={(e) => e.preventDefault()}
          // The settings, on their way over it.
          onFocusOutside={(e) => e.preventDefault()}
        >
          <DialogTitle className="px-5 pt-4 pb-3 font-display text-xl font-semibold tracking-tight">
            Flymail
          </DialogTitle>
          <DialogDescription className="sr-only">Cartelle e impostazioni</DialogDescription>
          <div
            className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-3 pb-3"
            onClick={(e) => {
              // A folder is a place to go; a calendar shown or hidden is not.
              if ((e.target as Element).closest("[data-goes]")) setOpen(false);
            }}
          >
            {section === "calendar" ? (
              <CalendarSidebar />
            ) : section === "contacts" ? (
              <ContactsSidebar />
            ) : (
              <MailNav />
            )}
          </div>
          <div className="flex shrink-0 items-center gap-2 border-t px-4 py-2">
            <SyncStatus />
            <Button
              variant="ghost"
              size="sm"
              className="text-muted-foreground"
              onClick={() => {
                setSettingsOpen(true);
                // Not before: the list would light up for a moment between the two.
                setTimeout(() => setOpen(false), COVERED_MS);
              }}
            >
              <Settings /> Impostazioni
            </Button>
          </div>
        </DialogPrimitive.Content>
      </DialogPortal>
    </Dialog>
  );
}
