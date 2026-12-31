import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, Check, Moon, Search, SearchX, Sun, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Input } from "@/components/ui/input";
import { Slider } from "@/components/ui/slider";
import { Switch } from "@/components/ui/switch";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { DevicesSection } from "@/features/devices/devices-section";
import { AgentsSection } from "@/features/agents/agents-section";
import { useMail } from "@/features/mail/store";
import { AdvancedSection } from "@/features/settings/advanced-section";
import { AccountsSection } from "@/features/settings/accounts-section";
import { CalendarSection } from "@/features/settings/calendar-section";
import { ComposeSection } from "@/features/settings/compose-section";
import { GeneralSection } from "@/features/settings/general-section";
import { GesturesSection } from "@/features/settings/gestures-section";
import { InboxSection } from "@/features/settings/inbox-section";
import { NotificationsSection } from "@/features/settings/notifications-section";
import { AiSection } from "@/features/settings/ai-section";
import { DeviceSection } from "@/features/settings/device-section";
import { NotHere } from "@/features/settings/not-here";
import { PrivacySection } from "@/features/settings/privacy-section";
import { Row } from "@/features/settings/row";
import { HomeSection } from "@/features/settings/home-section";
import { GROUPS, NOT_HERE, SECTIONS, type SectionId } from "@/features/settings/sections";
import { searchSettings } from "@/features/settings/settings-index";
import { ShortcutsSection } from "@/features/settings/shortcuts-section";
import { SignaturesSection } from "@/features/settings/signatures-section";
import { TemplatesSection } from "@/features/settings/templates-section";
import { UpdatesSection } from "@/features/settings/updates-section";
import { ACCENT_CHOICES } from "@/lib/accent";
import { isPhone } from "@/lib/platform";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import { keyOf } from "@/lib/shortcuts";
import type { AiTone } from "@/lib/bindings";
import type { Appearance } from "@/lib/settings-model";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

export function SettingsDialog() {
  const open = useMail((s) => s.settingsOpen);
  const setOpen = useMail((s) => s.setSettingsOpen);
  const requested = useMail((s) => s.settingsSection);
  const [picked, setSection] = useState<SectionId>("appearance");
  // Opening from elsewhere (e.g. the update toast) asks for a section until the user picks one.
  const section = SECTIONS.find((s) => s.id === requested)?.id ?? picked;
  // A phone shows the list of the sections, then one of them.
  const [listing, setListing] = useState(true);
  const paged = !isPhone || requested !== null || !listing;
  const toList = () => {
    setListing(true);
    if (requested) setOpen(true);
  };
  const pick = (id: SectionId) => {
    setListing(false);
    setSection(id);
    page.current?.scrollTo?.(0, 0);
    if (requested) setOpen(true);
  };
  const current = SECTIONS.find((s) => s.id === section)!;
  const [query, setQuery] = useState("");
  const results = query.trim() ? searchSettings(query) : null;
  const field = useRef<HTMLInputElement>(null);
  /** A result: the name of a section alone opens it from the top. */
  const show = (id: SectionId, label: string) =>
    label === SECTIONS.find((s) => s.id === id)?.label
      ? setOpen(true, id)
      : setOpen(true, id, label);
  const page = useRef<HTMLDivElement>(null);
  const setting = useMail((s) => s.setting);
  useEffect(() => {
    if (!open || setting === null) return;
    // After the section is there.
    const timer = setTimeout(() => {
      const row = [...(page.current?.querySelectorAll("[data-setting]") ?? [])].find(
        (el) => el.getAttribute("data-setting") === setting,
      );
      row?.scrollIntoView({ block: "center" });
      row?.animate?.([{ background: "var(--selection)" }, { background: "transparent" }], {
        duration: 1600,
        easing: "ease-in",
      });
    }, 120);
    return () => clearTimeout(timer);
  }, [open, setting, section]);

  return (
    <Dialog
      // On a phone it covers everything: see SideMenu in phone-shell.tsx.
      modal={!isPhone}
      open={open}
      onOpenChange={(o) => {
        if (!o) setListing(true);
        setOpen(o);
      }}
    >
      <DialogContent
        data-whole-screen={isPhone ? "" : undefined}
        className="flex h-[min(720px,88vh)] w-[min(1020px,92vw)] max-w-none gap-0 overflow-hidden rounded-island p-0 sm:max-w-none"
        // There is nothing outside of it on a phone but what it opened.
        onInteractOutside={(e) => isPhone && e.preventDefault()}
        // The keyboard of a phone would cover the list.
        onOpenAutoFocus={(e) => isPhone && e.preventDefault()}
        onKeyDown={(e) => {
          if (keyOf(e.nativeEvent) !== "mod+f") return;
          e.preventDefault();
          field.current?.select();
        }}
        onEscapeKeyDown={(e) => {
          if (!isPhone || !paged) return;
          e.preventDefault();
          toList();
        }}
      >
        <nav
          aria-label="Sezioni delle impostazioni"
          className={cn(
            "flex w-64 shrink-0 flex-col border-r bg-canvas/50 phone:w-full phone:border-0 phone:bg-transparent",
            isPhone && paged && "hidden",
          )}
        >
          <div className="shrink-0 px-3 pt-4 pb-2.5 phone:px-4">
            <DialogTitle className="px-1 pb-3 font-display text-lg font-semibold">
              Impostazioni
            </DialogTitle>
            <DialogDescription className="sr-only">
              Personalizza l'aspetto e il comportamento di Flymail.
            </DialogDescription>
            <div className="relative">
              <Search
                className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-primary"
                strokeWidth={2.2}
              />
              <Input
                ref={field}
                type="search"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => {
                  const first = results?.[0];
                  if (e.key === "Enter" && first) show(first.section, first.label);
                  if (e.key === "Escape" && query) {
                    // The first Escape empties the field, the next one closes the window.
                    e.stopPropagation();
                    setQuery("");
                  }
                }}
                placeholder="Cerca un'impostazione"
                aria-label="Cerca nelle impostazioni"
                className="h-9.5 rounded-xl border-primary/35 bg-island pr-8 pl-9 text-sm shadow-island phone:h-12 phone:rounded-2xl phone:pl-10 [&::-webkit-search-cancel-button]:hidden"
              />
              {query && (
                <button
                  type="button"
                  aria-label="Svuota la ricerca"
                  onClick={() => {
                    setQuery("");
                    field.current?.focus();
                  }}
                  className="absolute top-1/2 right-2 flex size-6 -translate-y-1/2 items-center justify-center rounded-full text-muted-foreground hover:bg-hover hover:text-foreground"
                >
                  <X className="size-3.5" />
                </button>
              )}
            </div>
          </div>
          <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-3 pb-3 phone:px-4">
            {results?.map(({ section: id, label }) => {
              const s = SECTIONS.find((x) => x.id === id)!;
              return (
                <button
                  key={`${id}:${label}`}
                  onClick={() => show(id, label)}
                  className={cn(
                    "flex items-center gap-2.5 rounded-lg px-2 py-1.5 text-left text-sm hover:bg-hover phone:gap-4 phone:py-2.5",
                    setting === label && section === id && "bg-selection",
                  )}
                >
                  <s.icon className="size-4 shrink-0 text-muted-foreground" strokeWidth={1.75} />
                  <span className="min-w-0">
                    <span className="block leading-5">{label}</span>
                    {label !== s.label && (
                      <span className="block text-xs text-muted-foreground">{s.label}</span>
                    )}
                  </span>
                </button>
              );
            })}
            {results?.length === 0 && (
              <div className="flex flex-col items-center gap-2 px-2 py-8 text-center text-sm text-muted-foreground">
                <SearchX className="size-7" strokeWidth={1.4} />
                Nessuna impostazione trovata.
              </div>
            )}
            {!results &&
              GROUPS.map((g) => (
                <div key={g.title} role="group" aria-label={g.title} className="flex flex-col">
                  <h3 className="px-2 pt-2.5 pb-1 text-2xs font-semibold tracking-wide text-muted-foreground uppercase phone:pt-4">
                    {g.title}
                  </h3>
                  {g.sections.map(({ id, label, icon: Icon }) => (
                    <button
                      key={id}
                      onClick={() => pick(id)}
                      aria-current={section === id ? "page" : undefined}
                      className={cn(
                        "flex h-8 shrink-0 items-center gap-2.5 rounded-lg px-2 text-left text-sm text-foreground/85 hover:bg-hover phone:h-12 phone:gap-4",
                        !isPhone && section === id && "bg-selection font-medium text-foreground",
                      )}
                    >
                      <Icon className="size-4 text-muted-foreground" strokeWidth={1.75} />
                      <span className="min-w-0 flex-1 truncate">{label}</span>
                      {NOT_HERE[id] && (
                        <span className="shrink-0 text-2xs text-muted-foreground">
                          Solo computer
                        </span>
                      )}
                    </button>
                  ))}
                </div>
              ))}
          </div>
        </nav>
        <div
          ref={page}
          className={cn(
            "min-w-0 flex-1 overflow-y-auto px-8 py-7 phone:px-4 phone:py-2",
            !paged && "hidden",
          )}
        >
          <h2 className="mb-6 flex items-center gap-1 font-display text-2xl font-semibold tracking-tight phone:sticky phone:-top-2 phone:z-10 phone:-mx-4 phone:mb-3 phone:h-13 phone:shrink-0 phone:bg-background phone:px-4 phone:text-xl">
            {isPhone && (
              <Button
                variant="ghost"
                size="icon-sm"
                className="-ml-2 text-muted-foreground"
                aria-label="Tutte le impostazioni"
                onClick={toList}
              >
                <ArrowLeft />
              </Button>
            )}
            {current.label}
            {isPhone && (
              <Button
                variant="ghost"
                size="icon-sm"
                className="-mr-2 ml-auto text-muted-foreground"
                aria-label="Cerca nelle impostazioni"
                onClick={() => {
                  toList();
                  requestAnimationFrame(() => field.current?.focus());
                }}
              >
                <Search />
              </Button>
            )}
          </h2>
          {NOT_HERE[section] && <NotHere icon={current.icon} text={NOT_HERE[section]} />}
          {section === "phone" && <DeviceSection />}
          {section === "ai" && <AiSection />}
          {section === "general" && <GeneralSection />}
          {section === "calendar" && <CalendarSection />}
          {section === "appearance" && <AppearanceSection />}
          {section === "home" && <HomeSection />}
          {section === "accounts" && <AccountsSection />}
          {section === "devices" && <DevicesSection />}
          {section === "inbox" && <InboxSection />}
          {section === "gestures" && <GesturesSection />}
          {section === "compose" && <ComposeSection />}
          {section === "signatures" && <SignaturesSection />}
          {section === "templates" && <TemplatesSection />}
          {section === "privacy" && <PrivacySection />}
          {section === "shortcuts" && !NOT_HERE.shortcuts && <ShortcutsSection />}
          {section === "agents" && !NOT_HERE.agents && <AgentsSection />}
          {section === "updates" && <UpdatesSection />}
          {section === "notifications" && <NotificationsSection />}
          {section === "advanced" && <AdvancedSection />}
          {section === "about" && <AboutSection />}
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
        data-preview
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
        <div className="flex gap-4 phone:gap-2 phone:[&_[data-preview]]:w-full phone:[&>button]:flex-1">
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
          "Sistema" segue il tema di {isPhone ? "Android" : "macOS o Windows"}, anche mentre l'app è
          aperta.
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
        <Row label="Home" hint="Disposizione, sezioni e sfondi per il tema chiaro e quello scuro.">
          <Button
            variant="outline"
            size="sm"
            onClick={() => useMail.getState().setSettingsOpen(true, "home")}
          >
            Personalizza
          </Button>
        </Row>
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
        <Row
          label="Adatta le mail al tema scuro"
          hint="Gli sfondi bianchi diventano scuri. In ogni messaggio puoi tornare ai colori originali."
          htmlFor="dark-mail"
        >
          <Switch
            id="dark-mail"
            checked={a.darkMail}
            onCheckedChange={(darkMail) => setAppearance({ darkMail })}
          />
        </Row>
        <AiTones />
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

const AI_TONES: { id: AiTone; label: string }[] = [
  { id: "aurora", label: "Aurora" },
  { id: "nebula", label: "Nebulosa" },
  { id: "night", label: "Notte" },
];

/** The gradient of the AI, one for each theme. */
function AiTones() {
  const { appearance } = useSettings();
  const { setAppearance } = useUpdateSettings();
  return (
    <div data-setting="Colore dell'AI" className="border-b py-3.5">
      <h3 className="text-sm font-medium">Colore dell'AI</h3>
      <p className="mt-0.5 mb-3 text-xs text-muted-foreground">
        La sfumatura che distingue tutto quello che fa l'AI, una per tema.
      </p>
      <div className="grid gap-3 sm:grid-cols-2">
        {(
          [
            ["aiLight", "Con il tema chiaro", Sun],
            ["aiDark", "Con il tema scuro", Moon],
          ] as const
        ).map(([key, title, Icon]) => (
          <div key={key} role="radiogroup" aria-label={`Colore dell'AI, ${title.toLowerCase()}`}>
            <p className="mb-2 flex items-center gap-1.5 text-xs text-muted-foreground">
              <Icon className="size-3.5" /> {title}
            </p>
            <div className="grid grid-cols-3 gap-2">
              {AI_TONES.map((t) => {
                const chosen = appearance[key] === t.id;
                return (
                  <button
                    key={t.id}
                    type="button"
                    role="radio"
                    aria-checked={chosen}
                    onClick={() => setAppearance({ [key]: t.id })}
                    className="group flex min-w-0 flex-col gap-1.5 text-left outline-none"
                  >
                    <span
                      data-ai={t.id}
                      className={cn(
                        "ai-swatch ai-shine flex h-11 items-center justify-center rounded-xl ring-offset-2 ring-offset-background transition-[scale,box-shadow] group-hover:scale-[1.03] group-focus-visible:ring-2 group-focus-visible:ring-ring",
                        chosen && "ring-2 ring-foreground/40",
                      )}
                    >
                      {chosen && <Check className="size-4.5 text-white" strokeWidth={3} />}
                    </span>
                    <span className="truncate text-xs">{t.label}</span>
                  </button>
                );
              })}
            </div>
          </div>
        ))}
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
