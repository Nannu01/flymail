import { ResizableHandle, ResizablePanel, ResizablePanelGroup } from "@/components/ui/resizable";
import { AccountWizard } from "@/features/accounts/account-wizard";
import { ApprovalDialog } from "@/features/agents/approval-dialog";
import { useAgentEvents } from "@/features/agents/data";
import { useNow } from "@/features/calendar/now";
import { CalendarSection } from "@/features/calendar/calendar-view";
import { ScopeDialog } from "@/features/calendar/scope-dialog";
import { Commander } from "@/features/command/commander";
import { ComposeLayer } from "@/features/compose/compose-layer";
import { ContactsSection } from "@/features/contacts/contacts-view";
import { Backdrop } from "@/features/home/backdrop";
import { momentOf } from "@/features/home/greeting";
import { HomeSection } from "@/features/home/home-view";
import { ConfirmBulk } from "@/features/mail/confirm-bulk";
import { PickerDialog } from "@/features/mail/picker";
import { Reader } from "@/features/mail/reader";
import { useMail } from "@/features/mail/store";
import { UnsubscribeDialog } from "@/features/mail/unsubscribe";
import { ThreadList } from "@/features/mail/thread-list";
import { SettingsDialog } from "@/features/settings/settings-dialog";
import { useSettings } from "@/lib/settings";
import { useEffectiveTheme } from "@/lib/theme";

import { Sidebar } from "./sidebar";
import { useGlobalShortcuts } from "./shortcuts";
import { useShell } from "./use-shell";
import { useSidebarSlide } from "./use-sidebar-slide";

/** Island layout (docs/UI_SPEC.md §1, §3): islands on a darker canvas, 8 px apart. */
export function AppShell() {
  useGlobalShortcuts();
  useShell();
  useAgentEvents();
  const section = useMail((s) => s.section);
  const { home } = useSettings();
  const theme = useEffectiveTheme();
  const now = useNow();

  return (
    <div
      data-everywhere={home.everywhere ? "" : undefined}
      className="relative isolate flex h-full gap-2 overflow-clip bg-canvas p-2"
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
      <BesideSidebar>
        <div key={section} className="come-in h-full">
          {section === "mail" && <MailSection />}
          {section === "home" && <HomeSection />}
          {section === "calendar" && <CalendarSection />}
          {section === "contacts" && <ContactsSection />}
        </div>
        <ComposeLayer />
      </BesideSidebar>
      <PickerDialog />
      <ConfirmBulk />
      <UnsubscribeDialog />
      <ScopeDialog />
      <Commander />
      <SettingsDialog />
      <AccountWizard />
      <ApprovalDialog />
    </div>
  );
}

/** Apart from the shell, so that moving the sidebar does not draw the sections again. */
function BesideSidebar({ children }: { children: React.ReactNode }) {
  const { width, nav, main } = useSidebarSlide();
  return (
    <>
      <div className="relative shrink-0" style={{ width }}>
        <Sidebar ref={nav} />
      </div>
      <main ref={main} className="relative min-w-0 flex-1">
        {children}
      </main>
    </>
  );
}

function MailSection() {
  const { readingPane } = useSettings().appearance;
  const selectedId = useMail((s) => s.selectedId);
  const select = useMail((s) => s.select);

  if (readingPane === "off") {
    return selectedId === null ? <ThreadList /> : <Reader onBack={() => select(null)} />;
  }
  const vertical = readingPane === "bottom";
  return (
    <ResizablePanelGroup orientation={vertical ? "vertical" : "horizontal"} className="h-full">
      <ResizablePanel
        id="list"
        defaultSize={vertical ? "45%" : "380px"}
        minSize={vertical ? "25%" : "300px"}
        maxSize={vertical ? "75%" : "520px"}
      >
        <ThreadList />
      </ResizablePanel>
      <ResizableHandle
        className={
          vertical ? "h-2 w-full bg-transparent after:hidden" : "w-2 bg-transparent after:hidden"
        }
      />
      <ResizablePanel id="reader" minSize={vertical ? "20%" : "360px"}>
        <Reader />
      </ResizablePanel>
    </ResizablePanelGroup>
  );
}
