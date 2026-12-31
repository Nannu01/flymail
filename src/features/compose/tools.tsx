/** The tools under a message being written: each has its window, all made the same way, and one
 * at a time is open (docs/UI_SPEC.md §8). */
import {
  CalendarClock,
  Check,
  ChevronDown,
  Clock,
  FilePlus2,
  Hourglass,
  LayoutTemplate,
  Moon,
  Paperclip,
  PenOff,
  Plus,
  Search,
  Settings2,
  Signature as SignatureIcon,
  Sun,
  Sunrise,
  X,
  type LucideIcon,
} from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useId, useState } from "react";

import { AttachmentTile } from "@/components/mail/attachment";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Switch } from "@/components/ui/switch";
import { useMail } from "@/features/mail/store";
import { formatSize, kindOf } from "@/lib/attachments";
import type { DraftFile_Serialize, Signature, Template_Serialize } from "@/lib/bindings";
import { isPhone } from "@/lib/platform";
import { cn } from "@/lib/utils";

import { MAX_TOTAL, totalSize } from "./attach";
import { TOOL, type ToolName, type Tools } from "./use-tools";
import { FOLLOW_UPS, followUpText, laterChoices, USUAL_FOLLOW_UP } from "./templates";

const TONES = {
  primary: "bg-primary/12 text-primary",
  orange: "bg-orange-500/14 text-orange-600 dark:text-orange-400",
  quiet: "bg-hover text-muted-foreground",
};

function Panel({
  name,
  tools,
  trigger,
  icon: Icon,
  title,
  text,
  tone = "primary",
  aside,
  footer,
  children,
}: {
  name: ToolName;
  tools: Tools;
  trigger: React.ReactNode;
  icon: LucideIcon;
  title: string;
  text: string;
  tone?: keyof typeof TONES;
  aside?: React.ReactNode;
  footer?: React.ReactNode;
  children?: React.ReactNode;
}) {
  return (
    <Popover open={tools.open === name} onOpenChange={(o) => tools.set(name, o)}>
      <PopoverTrigger asChild>{trigger}</PopoverTrigger>
      <PopoverContent
        align="start"
        side="top"
        sideOffset={8}
        aria-label={title}
        className="flex max-h-(--radix-popover-content-available-height) w-80 flex-col overflow-hidden rounded-2xl p-0 shadow-float"
        onKeyDown={walk}
      >
        <header className="flex shrink-0 items-center gap-3 p-3.5">
          <span
            className={cn(
              "flex size-9 shrink-0 items-center justify-center rounded-xl transition-colors",
              TONES[tone],
            )}
          >
            <Icon className="size-4.5" strokeWidth={1.9} />
          </span>
          <div className="min-w-0 flex-1">
            <h3 className="text-sm leading-5 font-semibold">{title}</h3>
            <p className="text-xs leading-4 text-muted-foreground">{text}</p>
          </div>
          {aside}
        </header>
        {children}
        {footer && (
          <footer className="flex shrink-0 items-center gap-1 border-t bg-hover/40 p-2">
            {footer}
          </footer>
        )}
      </PopoverContent>
    </Popover>
  );
}

/** The arrows go through the choices, as in a menu. */
function walk(e: React.KeyboardEvent<HTMLElement>) {
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  if (e.target instanceof HTMLInputElement && e.target.type !== "search") return;
  const rows = [...e.currentTarget.querySelectorAll<HTMLElement>("[data-row]")];
  if (rows.length === 0) return;
  e.preventDefault();
  const at = rows.indexOf(document.activeElement as HTMLElement);
  const step = e.key === "ArrowDown" ? 1 : -1;
  rows[(at + step + rows.length) % rows.length]?.focus();
}

const Rows = ({ children }: { children: React.ReactNode }) => (
  <div className="flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto border-t p-1.5">
    {children}
  </div>
);

function Row({
  icon,
  label,
  text,
  end,
  chosen = false,
  onClick,
}: {
  icon: React.ReactNode;
  label: string;
  text?: string;
  end?: React.ReactNode;
  chosen?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      data-row
      aria-pressed={chosen || undefined}
      onClick={onClick}
      className={cn(
        "flex min-h-10 w-full items-center gap-3 rounded-xl px-2.5 py-1.5 text-left text-sm outline-none hover:bg-hover focus-visible:bg-hover [&_svg]:size-4 [&_svg]:shrink-0",
        chosen && "bg-selection hover:bg-selection focus-visible:bg-selection",
      )}
    >
      <span className="flex w-5 shrink-0 justify-center text-muted-foreground">{icon}</span>
      <span className="min-w-0 flex-1">
        <span className="block truncate leading-5">{label}</span>
        {text && (
          <span className="block truncate text-xs leading-4 text-muted-foreground">{text}</span>
        )}
      </span>
      {end}
    </button>
  );
}

const DAY = new Intl.DateTimeFormat("it-IT", { weekday: "short", day: "numeric", month: "short" });
const TIME = new Intl.DateTimeFormat("it-IT", { hour: "2-digit", minute: "2-digit" });

/** Evening, tomorrow, another day. */
function LaterIcon({ at }: { at: Date }) {
  if (at.getHours() >= 18) return <Moon />;
  return at.getHours() < 12 ? <Sunrise /> : <Sun />;
}

/** The other half of "Invia". */
export function SendLater({
  tools,
  disabled,
  onSend,
}: {
  tools: Tools;
  disabled: boolean;
  onSend: (at: number) => void;
}) {
  const [custom, setCustom] = useState(false);
  const [value, setValue] = useState("");
  const [late, setLate] = useState(false);
  const pick = (at: number) => {
    tools.set("later", false);
    onSend(at);
  };
  return (
    <Panel
      name="later"
      tools={tools}
      icon={Clock}
      title="Invia più tardi"
      text={
        isPhone
          ? "Parte da solo, se il telefono è acceso e c'è rete."
          : "Parte da solo, con il computer acceso e Flymail aperto."
      }
      trigger={
        <Button
          aria-label="Invia più tardi"
          title="Invia più tardi"
          disabled={disabled}
          className="gap-0.5 rounded-l-none border-l border-primary-foreground/25 px-2 has-[>svg]:px-2"
        >
          <Clock className="phone:hidden" /> <ChevronDown className="size-3.5" />
        </Button>
      }
    >
      <Rows>
        {laterChoices().map((c) => (
          <Row
            key={c.label}
            icon={<LaterIcon at={c.at} />}
            label={c.label}
            end={
              <span className="shrink-0 text-xs text-muted-foreground tabular">
                {DAY.format(c.at)} {TIME.format(c.at)}
              </span>
            }
            onClick={() => pick(c.at.getTime())}
          />
        ))}
        <Row
          icon={<CalendarClock />}
          label="Scegli data e ora"
          end={
            <ChevronDown
              className={cn("text-muted-foreground transition-transform", custom && "rotate-180")}
            />
          }
          onClick={() => setCustom(!custom)}
        />
        {custom && (
          <div className="flex flex-col gap-1.5 px-2 pt-1 pb-1.5">
            <div className="flex gap-1.5">
              <Input
                type="datetime-local"
                autoFocus
                aria-label="Data e ora di invio"
                value={value}
                onChange={(e) => {
                  setValue(e.target.value);
                  setLate(false);
                }}
                className="h-9 min-w-0 flex-1"
              />
              <Button
                className="h-9"
                disabled={!value}
                onClick={() => {
                  const at = new Date(value).getTime();
                  if (at > Date.now()) pick(at);
                  else setLate(true);
                }}
              >
                Programma
              </Button>
            </div>
            {late && <p className="text-xs text-destructive">Scegli un momento futuro.</p>}
          </div>
        )}
      </Rows>
    </Panel>
  );
}

/** "Tell me if nobody answers within…": a switch, then how long. */
export function FollowUp({
  tools,
  days,
  onChange,
}: {
  tools: Tools;
  days: number | null;
  onChange: (days: number | null) => void;
}) {
  const id = useId();
  const on = days !== null;
  const label = on ? followUpText(days) : "Avvisami se nessuno risponde";
  return (
    <Panel
      name="followUp"
      tools={tools}
      icon={Hourglass}
      tone={on ? "orange" : "quiet"}
      title="Avvisami se nessuno risponde"
      text={
        on
          ? "La conversazione torna in cima alla posta in arrivo."
          : "Attivalo per scegliere dopo quanto."
      }
      aside={
        <Switch
          id={id}
          aria-label="Avvisami se nessuno risponde"
          checked={on}
          onCheckedChange={(v) => onChange(v ? USUAL_FOLLOW_UP : null)}
          className="data-[state=checked]:bg-orange-500"
        />
      }
      trigger={
        <Button
          variant="ghost"
          size="sm"
          aria-label={label}
          title={label}
          className={cn(
            "ml-1 gap-1",
            TOOL,
            on &&
              "bg-orange-500/12 text-orange-600 hover:bg-orange-500/20 hover:text-orange-600 dark:text-orange-400 dark:hover:bg-orange-500/20 dark:hover:text-orange-400",
          )}
        >
          <Hourglass />
          {on && (
            <span className="tabular phone:hidden">
              {days} {days === 1 ? "giorno" : "giorni"}
            </span>
          )}
        </Button>
      }
    >
      <AnimatePresence initial={false}>
        {on && (
          <motion.div
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ duration: 0.18 }}
            className="overflow-hidden"
          >
            <div
              role="radiogroup"
              aria-label="Entro quando"
              className="grid grid-cols-2 gap-1.5 border-t p-3"
            >
              {FOLLOW_UPS.map((c) => (
                <button
                  key={c.days}
                  type="button"
                  role="radio"
                  data-row
                  aria-checked={c.days === days}
                  onClick={() => onChange(c.days)}
                  className={cn(
                    "h-9 rounded-xl border text-sm transition-[scale,background-color] outline-none hover:bg-hover focus-visible:ring-2 focus-visible:ring-ring active:scale-[0.97] phone:h-10",
                    c.days === days &&
                      "border-orange-500 bg-orange-500/12 font-medium hover:bg-orange-500/12",
                  )}
                >
                  {c.label}
                </button>
              ))}
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </Panel>
  );
}

/** What is attached, and how much still fits. */
export function Attach({
  tools,
  files,
  onChoose,
  onRemove,
}: {
  tools: Tools;
  files: DraftFile_Serialize[];
  onChoose: () => void;
  onRemove: (f: DraftFile_Serialize) => void;
}) {
  const size = totalSize(files);
  const n = files.length;
  const label = n === 0 ? "Allega" : n === 1 ? "Allega: 1 allegato" : `Allega: ${n} allegati`;
  return (
    <Panel
      name="files"
      tools={tools}
      icon={Paperclip}
      title="Allegati"
      text={n === 0 ? "Fino a 25 MB in tutto." : `${n} file, ${formatSize(size)} su 25 MB`}
      trigger={
        <Button variant="ghost" size="sm" className={TOOL} aria-label={label} title={label}>
          <span className="relative">
            <Paperclip />
            <AnimatePresence>
              {n > 0 && (
                <motion.span
                  key={n}
                  initial={{ scale: 0.3, opacity: 0 }}
                  animate={{ scale: 1, opacity: 1 }}
                  exit={{ scale: 0.3, opacity: 0 }}
                  transition={{ type: "spring", duration: 0.4, bounce: 0.5 }}
                  className="absolute -top-2 -right-2 flex h-3.75 min-w-3.75 items-center justify-center rounded-full bg-primary px-1 text-[9px] leading-none font-bold text-primary-foreground tabular"
                >
                  {n}
                </motion.span>
              )}
            </AnimatePresence>
          </span>
          <span className="phone:sr-only">Allega</span>
        </Button>
      }
      footer={
        <Button size="sm" className="flex-1 rounded-xl" data-row onClick={onChoose}>
          <Plus /> {n === 0 ? "Scegli i file" : "Aggiungi altri file"}
        </Button>
      }
    >
      {n > 0 ? (
        <>
          <div className="mx-3.5 mb-3 h-1.5 shrink-0 overflow-hidden rounded-full bg-hover">
            <motion.div
              className={cn(
                "h-full rounded-full",
                size > MAX_TOTAL * 0.85 ? "bg-destructive" : "bg-primary",
              )}
              initial={false}
              animate={{ width: `${Math.max(2, Math.min(100, (size / MAX_TOTAL) * 100))}%` }}
            />
          </div>
          <ul
            aria-label="Allegati"
            className="flex max-h-60 min-h-0 flex-col gap-0.5 overflow-y-auto border-t p-1.5"
          >
            <AnimatePresence initial={false}>
              {files.map((f) => (
                <motion.li
                  key={f.key}
                  layout
                  initial={{ opacity: 0, x: -10 }}
                  animate={{ opacity: 1, x: 0 }}
                  exit={{ opacity: 0, x: 16, transition: { duration: 0.14 } }}
                  className="flex min-h-11 items-center gap-2.5 rounded-xl px-2 hover:bg-hover"
                >
                  <AttachmentTile
                    kind={kindOf(f.filename, f.mime)}
                    filename={f.filename}
                    size={30}
                  />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-sm leading-5" title={f.filename}>
                      {f.filename}
                    </span>
                    <span className="block text-xs leading-4 text-muted-foreground tabular">
                      {formatSize(f.size)}
                    </span>
                  </span>
                  <Button
                    variant="ghost"
                    size="icon-xs"
                    className="text-muted-foreground hover:bg-destructive/12 hover:text-destructive"
                    aria-label={`Togli ${f.filename}`}
                    title="Togli"
                    onClick={() => onRemove(f)}
                  >
                    <X />
                  </Button>
                </motion.li>
              ))}
            </AnimatePresence>
          </ul>
        </>
      ) : (
        !isPhone && (
          <button
            type="button"
            tabIndex={-1}
            onClick={onChoose}
            className="mx-3.5 mb-3.5 flex flex-col items-center gap-1.5 rounded-xl border border-dashed px-4 py-5 text-center text-xs text-muted-foreground transition-colors hover:border-primary/60 hover:bg-primary/5"
          >
            <FilePlus2 className="size-6" strokeWidth={1.5} />
            Puoi anche trascinare i file sulla finestra del messaggio
          </button>
        )
      )}
    </Panel>
  );
}

/** The first words of some HTML. */
function wordsOf(html: string): string {
  const doc = new DOMParser().parseFromString(
    html.replace(/<\/p>|<br\s*\/?>/gi, " $&"),
    "text/html",
  );
  return (doc.body.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 90);
}

const manage = (section: "templates" | "signatures") => () =>
  useMail.getState().setSettingsOpen(true, section);

export function Templates({
  tools,
  templates,
  shortcut,
  onUse,
  onSave,
}: {
  tools: Tools;
  templates: Template_Serialize[];
  shortcut: string;
  onUse: (t: Template_Serialize) => void;
  onSave: () => void;
}) {
  const [query, setQuery] = useState("");
  const q = query.trim().toLowerCase();
  const shown = q
    ? templates.filter((t) => `${t.name} ${t.subject}`.toLowerCase().includes(q))
    : templates;
  const close = () => tools.set("templates", false);
  return (
    <Panel
      name="templates"
      tools={tools}
      icon={LayoutTemplate}
      title="Modelli"
      text={
        templates.length === 0
          ? "Testi pronti da riusare: qui non ce ne sono ancora."
          : "Il testo si aggiunge dove stai scrivendo."
      }
      trigger={
        <Button variant="ghost" size="sm" className={TOOL} title={`Modelli${shortcut}`}>
          <LayoutTemplate /> <span className="phone:sr-only">Modelli</span>
        </Button>
      }
      footer={
        <>
          <Button
            size="sm"
            variant="ghost"
            data-row
            className="rounded-xl"
            onClick={() => {
              close();
              onSave();
            }}
          >
            <Plus /> Salva questo testo
          </Button>
          <Button
            size="sm"
            variant="ghost"
            data-row
            className="ml-auto rounded-xl text-muted-foreground"
            onClick={manage("templates")}
          >
            <Settings2 /> Gestisci
          </Button>
        </>
      }
    >
      {templates.length > 5 && (
        <div className="relative mx-3.5 mb-3 shrink-0">
          <Search className="absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
          <Input
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Cerca un modello"
            aria-label="Cerca un modello"
            className="h-9 rounded-xl pl-8.5"
          />
        </div>
      )}
      {templates.length > 0 && (
        <Rows>
          {shown.map((t) => (
            <Row
              key={t.id}
              icon={<LayoutTemplate />}
              label={t.name}
              text={t.subject || wordsOf(t.bodyHtml)}
              end={
                t.attachments.length > 0 && (
                  <span className="flex items-center gap-0.5 text-xs text-muted-foreground tabular">
                    <Paperclip className="!size-3" /> {t.attachments.length}
                  </span>
                )
              }
              onClick={() => {
                close();
                onUse(t);
              }}
            />
          ))}
          {shown.length === 0 && (
            <p className="px-2.5 py-3 text-sm text-muted-foreground">
              Nessun modello con quel nome.
            </p>
          )}
        </Rows>
      )}
    </Panel>
  );
}

export function SignaturePicker({
  tools,
  signatures,
  current,
  onChoose,
}: {
  tools: Tools;
  signatures: Signature[];
  current: number | null;
  onChoose: (s: Signature | null) => void;
}) {
  const pick = (s: Signature | null) => () => {
    tools.set("signature", false);
    onChoose(s);
  };
  const check = <Check className="text-primary" strokeWidth={2.6} />;
  return (
    <Panel
      name="signature"
      tools={tools}
      icon={SignatureIcon}
      title="Firma"
      text={
        signatures.length === 0
          ? "Non ne hai ancora creata una."
          : "Sta in fondo al messaggio, prima del testo citato."
      }
      trigger={
        <Button variant="ghost" size="sm" className={TOOL} title="Firma">
          <SignatureIcon /> <span className="phone:sr-only">Firma</span>
        </Button>
      }
      footer={
        <Button
          size="sm"
          variant="ghost"
          data-row
          className="ml-auto rounded-xl text-muted-foreground"
          onClick={manage("signatures")}
        >
          <Settings2 /> {signatures.length === 0 ? "Crea una firma" : "Gestisci"}
        </Button>
      }
    >
      {signatures.length > 0 && (
        <Rows>
          {signatures.map((s) => (
            <Row
              key={s.id}
              icon={<SignatureIcon />}
              label={s.name}
              text={wordsOf(s.bodyHtml)}
              chosen={s.id === current}
              end={s.id === current && check}
              onClick={pick(s)}
            />
          ))}
          <Row
            icon={<PenOff />}
            label="Nessuna firma"
            chosen={current === null}
            end={current === null && check}
            onClick={pick(null)}
          />
        </Rows>
      )}
    </Panel>
  );
}
