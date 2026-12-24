import { BookUser, CalendarDays } from "lucide-react";
import { useCallback } from "react";

import { ResizableHandle, ResizablePanel, ResizablePanelGroup } from "@/components/ui/resizable";
import { AccountWizard } from "@/features/accounts/account-wizard";
import { ComposeLayer } from "@/features/compose/compose-layer";
import { useMailEvents } from "@/features/mail/data";
import { PickerDialog } from "@/features/mail/picker";
import { Reader } from "@/features/mail/reader";
import { useMail } from "@/features/mail/store";
import { ThreadList } from "@/features/mail/thread-list";
import { SettingsDialog } from "@/features/settings/settings-dialog";
import { useSettings } from "@/lib/settings";
import { useAutoUpdateCheck } from "@/lib/updates";

import { Sidebar } from "./sidebar";
import { useGlobalShortcuts } from "./shortcuts";

/** Island layout (docs/UI_SPEC.md §1, §3): islands on a darker canvas, 8 px apart. */
export function AppShell() {
  useGlobalShortcuts();
  useMailEvents();
  const section = useMail((s) => s.section);
  const setSettingsOpen = useMail((s) => s.setSettingsOpen);
  const openUpdates = useCallback(() => setSettingsOpen(true, "updates"), [setSettingsOpen]);
  useAutoUpdateCheck(openUpdates);

  return (
    <div className="flex h-full gap-2 bg-canvas p-2">
      <Sidebar />
      <main className="relative min-w-0 flex-1">
        {section === "mail" && <MailSection />}
        {section === "calendar" && (
          <Placeholder icon={CalendarDays} title="Calendario" phase="5">
            Viste giorno, settimana e mese dei calendari Google e iCloud, con eventi da creare e
            spostare trascinandoli.
          </Placeholder>
        )}
        {section === "contacts" && (
          <Placeholder icon={BookUser} title="Contatti" phase="5">
            La rubrica unificata di tutti gli account, con ricerca istantanea.
          </Placeholder>
        )}
        <ComposeLayer />
      </main>
      <PickerDialog />
      <SettingsDialog />
      <AccountWizard />
    </div>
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

function Placeholder({
  icon: Icon,
  title,
  phase,
  children,
}: {
  icon: typeof CalendarDays;
  title: string;
  phase: string;
  children: React.ReactNode;
}) {
  return (
    <section
      data-tauri-drag-region
      className="flex h-full flex-col items-center justify-center gap-3 rounded-island border bg-island px-8 text-center shadow-island"
    >
      <Icon className="size-10 text-muted-foreground" strokeWidth={1.1} />
      <h1 className="font-display text-3xl font-semibold tracking-tight">{title}</h1>
      <p className="max-w-md text-sm text-muted-foreground">{children}</p>
      <span className="rounded-full border px-3 py-1 text-xs text-muted-foreground">
        In arrivo nella fase {phase}
      </span>
    </section>
  );
}
