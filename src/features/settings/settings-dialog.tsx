import { useQuery } from "@tanstack/react-query";
import {
  Bell,
  Bot,
  CalendarDays,
  Check,
  Hand,
  Inbox,
  Info,
  Keyboard,
  LayoutTemplate,
  Palette,
  PenLine,
  RefreshCw,
  Settings2,
  Shield,
  Signature,
  SlidersHorizontal,
  UserRound,
  type LucideIcon,
} from "lucide-react";
import { useState } from "react";

import { Dialog, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Slider } from "@/components/ui/slider";
import { Switch } from "@/components/ui/switch";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { useMail } from "@/features/mail/store";
import { AccountsSection } from "@/features/settings/accounts-section";
import { ComposeSection } from "@/features/settings/compose-section";
import { GesturesSection } from "@/features/settings/gestures-section";
import { InboxSection } from "@/features/settings/inbox-section";
import { PrivacySection } from "@/features/settings/privacy-section";
import { Row } from "@/features/settings/row";
import { ShortcutsSection } from "@/features/settings/shortcuts-section";
import { SignaturesSection } from "@/features/settings/signatures-section";
import { TemplatesSection } from "@/features/settings/templates-section";
import { UpdatesSection } from "@/features/settings/updates-section";
import { ACCENT_CHOICES } from "@/lib/accent";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import type { Appearance } from "@/lib/settings-model";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

type SectionId =
  | "general"
  | "appearance"
  | "accounts"
  | "inbox"
  | "gestures"
  | "compose"
  | "signatures"
  | "templates"
  | "calendar"
  | "notifications"
  | "privacy"
  | "shortcuts"
  | "agents"
  | "updates"
  | "advanced"
  | "about";

const SECTIONS: { id: SectionId; label: string; icon: LucideIcon; phase?: string }[] = [
  { id: "general", label: "Generale", icon: Settings2, phase: "7" },
  { id: "appearance", label: "Aspetto", icon: Palette },
  { id: "accounts", label: "Account", icon: UserRound },
  { id: "inbox", label: "Posta in arrivo", icon: Inbox },
  { id: "gestures", label: "Gesti", icon: Hand },
  { id: "compose", label: "Composizione", icon: PenLine },
  { id: "signatures", label: "Firme", icon: Signature },
  { id: "templates", label: "Modelli", icon: LayoutTemplate },
  { id: "calendar", label: "Calendario", icon: CalendarDays, phase: "5" },
  { id: "notifications", label: "Notifiche", icon: Bell, phase: "7" },
  { id: "privacy", label: "Privacy", icon: Shield },
  { id: "shortcuts", label: "Scorciatoie", icon: Keyboard },
  { id: "agents", label: "Agenti (MCP)", icon: Bot, phase: "6" },
  { id: "updates", label: "Aggiornamenti", icon: RefreshCw },
  { id: "advanced", label: "Avanzate", icon: SlidersHorizontal, phase: "7" },
  { id: "about", label: "Informazioni", icon: Info },
];

export function SettingsDialog() {
  const open = useMail((s) => s.settingsOpen);
  const setOpen = useMail((s) => s.setSettingsOpen);
  const requested = useMail((s) => s.settingsSection);
  const [picked, setSection] = useState<SectionId>("appearance");
  // Opening from elsewhere (e.g. the update toast) asks for a section until the user picks one.
  const section = SECTIONS.find((s) => s.id === requested)?.id ?? picked;
  const pick = (id: SectionId) => {
    setSection(id);
    if (requested) setOpen(true);
  };
  const current = SECTIONS.find((s) => s.id === section)!;

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogContent className="flex h-[min(720px,88vh)] w-[min(960px,92vw)] max-w-none gap-0 overflow-hidden rounded-island p-0 sm:max-w-none">
        <nav
          aria-label="Sezioni delle impostazioni"
          className="flex w-56 shrink-0 flex-col gap-0.5 overflow-y-auto border-r bg-canvas/50 p-3"
        >
          <DialogTitle className="px-2 pt-1 pb-3 font-display text-lg font-semibold">
            Impostazioni
          </DialogTitle>
          <DialogDescription className="sr-only">
            Personalizza l'aspetto e il comportamento di Flymail.
          </DialogDescription>
          {SECTIONS.map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              onClick={() => pick(id)}
              aria-current={section === id ? "page" : undefined}
              className={cn(
                "flex h-8 items-center gap-2.5 rounded-lg px-2 text-left text-sm text-foreground/85 hover:bg-hover",
                section === id && "bg-selection font-medium text-foreground",
              )}
            >
              <Icon className="size-4 text-muted-foreground" strokeWidth={1.75} />
              {label}
            </button>
          ))}
        </nav>
        <div className="min-w-0 flex-1 overflow-y-auto px-8 py-7">
          <h2 className="mb-6 font-display text-2xl font-semibold tracking-tight">
            {current.label}
          </h2>
          {section === "appearance" && <AppearanceSection />}
          {section === "accounts" && <AccountsSection />}
          {section === "inbox" && <InboxSection />}
          {section === "gestures" && <GesturesSection />}
          {section === "compose" && <ComposeSection />}
          {section === "signatures" && <SignaturesSection />}
          {section === "templates" && <TemplatesSection />}
          {section === "privacy" && <PrivacySection />}
          {section === "shortcuts" && <ShortcutsSection />}
          {section === "updates" && <UpdatesSection />}
          {section === "about" && <AboutSection />}
          {current.phase && (
            <p className="text-sm text-muted-foreground">
              Queste impostazioni arrivano con le funzioni della fase {current.phase}.
            </p>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}

function ThemeCard({
  value,
  label,
  current,
  onSelect,
}: {
  value: Appearance["theme"];
  label: string;
  current: Appearance["theme"];
  onSelect: (v: Appearance["theme"]) => void;
}) {
  const preview = (dark: boolean) => (
    <div
      className={cn(
        "flex h-full gap-1 p-1.5",
        dark ? "bg-[oklch(0.13_0.004_265)]" : "bg-[oklch(0.955_0.003_265)]",
      )}
    >
      {[0.28, 0.36, 0.36].map((w, i) => (
        <div
          key={i}
          className={cn("rounded-[5px]", dark ? "bg-[oklch(0.185_0.005_265)]" : "bg-white")}
          style={{ flex: w }}
        />
      ))}
    </div>
  );
  return (
    <button
      onClick={() => onSelect(value)}
      aria-pressed={current === value}
      className="group flex flex-col gap-2 text-left"
    >
      <div
        className={cn(
          "h-20 w-36 overflow-hidden rounded-xl border-2 transition-colors",
          current === value
            ? "border-primary"
            : "border-border group-hover:border-muted-foreground/40",
        )}
      >
        {value === "system" ? (
          <div className="grid h-full grid-cols-2">
            {preview(false)}
            {preview(true)}
          </div>
        ) : (
          preview(value === "dark")
        )}
      </div>
      <span className="text-sm">{label}</span>
    </button>
  );
}

function AppearanceSection() {
  const { appearance: a } = useSettings();
  const { setAppearance } = useUpdateSettings();

  return (
    <div className="flex flex-col">
      <div className="pb-5">
        <div className="mb-3 text-sm font-medium">Tema</div>
        <div className="flex gap-4">
          <ThemeCard
            value="system"
            label="Sistema"
            current={a.theme}
            onSelect={(theme) => setAppearance({ theme })}
          />
          <ThemeCard
            value="light"
            label="Chiaro"
            current={a.theme}
            onSelect={(theme) => setAppearance({ theme })}
          />
          <ThemeCard
            value="dark"
            label="Scuro"
            current={a.theme}
            onSelect={(theme) => setAppearance({ theme })}
          />
        </div>
        <p className="mt-2 text-xs text-muted-foreground">
          "Sistema" segue il tema di macOS o Windows, anche mentre l'app è aperta.
        </p>
      </div>

      <div className="border-t py-4">
        <div className="mb-3 text-sm font-medium">Colore d'accento</div>
        <div className="flex flex-wrap gap-2" role="radiogroup" aria-label="Colore d'accento">
          {ACCENT_CHOICES.map((p) => {
            const color = p.color;
            const selected =
              Math.abs(a.accent.h - color.h) < 0.5 && Math.abs(a.accent.c - color.c) < 0.005;
            return (
              <button
                key={p.id}
                role="radio"
                aria-checked={selected}
                aria-label={p.name}
                title={p.name}
                onClick={() => setAppearance({ accent: color })}
                className="flex size-8 items-center justify-center rounded-full ring-offset-2 ring-offset-background transition hover:scale-105 aria-checked:ring-2 aria-checked:ring-foreground/30"
                style={{ background: `oklch(${color.l} ${color.c} ${color.h})` }}
              >
                {selected && <Check className="size-4 text-white" strokeWidth={2.5} />}
              </button>
            );
          })}
        </div>
      </div>

      <div className="border-t">
        <Row label="Densità" hint="Righe più alte con anteprima, o più compatte su una riga.">
          <ToggleGroup
            type="single"
            variant="outline"
            size="sm"
            value={a.density}
            onValueChange={(v) => v && setAppearance({ density: v as Appearance["density"] })}
          >
            <ToggleGroupItem value="comfortable" className="px-3">
              Comoda
            </ToggleGroupItem>
            <ToggleGroupItem value="compact" className="px-3">
              Compatta
            </ToggleGroupItem>
          </ToggleGroup>
        </Row>
        <Row label="Dimensione del testo" hint={`${Math.round(a.uiScale * 100)}%`}>
          <Slider
            className="w-48"
            min={90}
            max={125}
            step={5}
            value={[Math.round(a.uiScale * 100)]}
            onValueChange={([v]) => v !== undefined && setAppearance({ uiScale: v / 100 })}
            aria-label="Dimensione del testo"
          />
        </Row>
        <Row label="Righe di anteprima" hint="Quante righe del messaggio mostrare nella lista.">
          <ToggleGroup
            type="single"
            variant="outline"
            size="sm"
            value={String(a.previewLines)}
            onValueChange={(v) => v && setAppearance({ previewLines: Number(v) })}
          >
            {["0", "1", "2"].map((n) => (
              <ToggleGroupItem key={n} value={n} className="w-9">
                {n}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        </Row>
        <Row label="Mostra avatar" htmlFor="avatars">
          <Switch
            id="avatars"
            checked={a.showAvatars}
            onCheckedChange={(showAvatars) => setAppearance({ showAvatars })}
          />
        </Row>
        <Row
          label="Mostra allegati nella lista"
          hint="Chip con il tipo di file sotto ogni messaggio."
          htmlFor="chips"
        >
          <Switch
            id="chips"
            checked={a.showAttachmentChips}
            onCheckedChange={(showAttachmentChips) => setAppearance({ showAttachmentChips })}
          />
        </Row>
        <Row
          label="Indicatore dell'account"
          hint="Come si vede l'account di ogni messaggio nella posta unificata."
        >
          <Select
            value={a.accountIndicator}
            onValueChange={(v) =>
              setAppearance({ accountIndicator: v as Appearance["accountIndicator"] })
            }
          >
            <SelectTrigger className="w-40" aria-label="Indicatore dell'account">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="stripe">Striscia</SelectItem>
              <SelectItem value="dot">Puntino</SelectItem>
              <SelectItem value="ring">Anello sull'avatar</SelectItem>
              <SelectItem value="none">Nessuno</SelectItem>
            </SelectContent>
          </Select>
        </Row>
        <Row label="Pannello di lettura">
          <Select
            value={a.readingPane}
            onValueChange={(v) => setAppearance({ readingPane: v as Appearance["readingPane"] })}
          >
            <SelectTrigger className="w-40" aria-label="Pannello di lettura">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="right">A destra</SelectItem>
              <SelectItem value="bottom">Sotto la lista</SelectItem>
              <SelectItem value="off">Nessuno (pagina intera)</SelectItem>
            </SelectContent>
          </Select>
        </Row>
        <Row
          label="Barra laterale compressa"
          hint="Solo icone. Anche con ⌘\ o Ctrl+\."
          htmlFor="collapsed"
        >
          <Switch
            id="collapsed"
            checked={a.sidebarCollapsed}
            onCheckedChange={(sidebarCollapsed) => setAppearance({ sidebarCollapsed })}
          />
        </Row>
        <Row label="Riduci animazioni" hint="Le transizioni diventano immediate." htmlFor="motion">
          <Switch
            id="motion"
            checked={a.reduceMotion}
            onCheckedChange={(reduceMotion) => setAppearance({ reduceMotion })}
          />
        </Row>
      </div>
    </div>
  );
}

function AboutSection() {
  const { data } = useQuery({ queryKey: ["app-info"], queryFn: api.appInfo });
  if (!data) return null;
  const db = data.database;
  return (
    <dl className="grid grid-cols-[10rem_1fr] gap-y-2 text-sm">
      <dt className="text-muted-foreground">Versione</dt>
      <dd className="tabular">{data.version}</dd>
      <dt className="text-muted-foreground">Piattaforma</dt>
      <dd>{data.platform}</dd>
      <dt className="text-muted-foreground">Database</dt>
      <dd>
        {db.status === "ready" ? (
          <>
            Cifrato con SQLCipher <span className="font-mono text-xs">{db.cipherVersion}</span>,
            schema v{db.schemaVersion}
          </>
        ) : (
          <span className="text-destructive">Non disponibile: {db.message}</span>
        )}
      </dd>
    </dl>
  );
}
