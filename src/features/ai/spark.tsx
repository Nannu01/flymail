/** How everything the AI does looks: its gradient, its icon, its buttons (docs/UI_SPEC.md §2). */
import { Sparkles, type LucideIcon } from "lucide-react";

import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

const INK = "ai-ink";

/** The gradient of the icons. Once in the page: strokes can only point at one that is there. */
export function AiInk() {
  return (
    <svg aria-hidden width="0" height="0" className="pointer-events-none absolute">
      <defs>
        <linearGradient id={INK} x1="0" y1="0" x2="24" y2="24" gradientUnits="userSpaceOnUse">
          <stop offset="0" stopColor="var(--ai-a)" />
          <stop offset="0.55" stopColor="var(--ai-b)" />
          <stop offset="1" stopColor="var(--ai-c)" />
        </linearGradient>
      </defs>
    </svg>
  );
}

export function AiIcon({
  icon: Icon = Sparkles,
  busy = false,
  className,
}: {
  icon?: LucideIcon;
  busy?: boolean;
  className?: string;
}) {
  return (
    <Icon
      aria-hidden
      stroke={`url(#${INK})`}
      strokeWidth={2}
      className={cn("size-4 shrink-0 text-ai dark:brightness-150", busy && "ai-breathe", className)}
    />
  );
}

/** The main action of the AI. */
export function AiButton({
  busy = false,
  className,
  ...props
}: React.ComponentProps<typeof Button> & { busy?: boolean }) {
  return (
    <Button
      data-busy={busy}
      className={cn(
        "ai-fill ai-shine rounded-full text-white shadow-[0_6px_18px_-8px_var(--ai-a)] transition-[scale,box-shadow,opacity] hover:shadow-[0_8px_24px_-8px_var(--ai-a)] active:scale-[0.97]",
        className,
      )}
      {...props}
    />
  );
}

/** A small one, to start something: a pill in the color of the AI. */
export function AiPill({
  icon,
  pressed,
  busy = false,
  className,
  children,
  ...props
}: Omit<React.ComponentProps<"button">, "aria-pressed"> & {
  icon?: LucideIcon;
  pressed?: boolean;
  busy?: boolean;
}) {
  return (
    <button
      type="button"
      aria-pressed={pressed}
      data-busy={busy}
      className={cn(
        "ai-soft ai-shine inline-flex h-7 shrink-0 items-center gap-1.5 rounded-full px-2.5 text-xs font-medium whitespace-nowrap text-ai transition-[scale,filter] outline-none hover:brightness-105 focus-visible:ring-[3px] focus-visible:ring-ai/40 active:scale-[0.97] disabled:opacity-50 phone:h-9 phone:px-3.5",
        pressed && "ring-1 ring-ai/50",
        className,
      )}
      {...props}
    >
      <AiIcon icon={icon} busy={busy} className="size-3.5 phone:size-4" />
      {children}
    </button>
  );
}

/** The window of an answer: a title, its tools, what the AI says. */
export function AiBox({
  title,
  icon,
  busy = false,
  tools,
  className,
  children,
  ...props
}: Omit<React.ComponentProps<"section">, "title"> & {
  title: string;
  icon?: LucideIcon;
  busy?: boolean;
  tools?: React.ReactNode;
}) {
  return (
    <section
      aria-label={title}
      data-busy={busy}
      className={cn("ai-box flex min-w-0 flex-col gap-2.5 rounded-2xl px-4 py-3", className)}
      {...props}
    >
      <div className="flex min-h-6 items-center gap-2">
        <AiIcon icon={icon} busy={busy} />
        <h3 className="ai-text mr-auto text-sm font-semibold">{title}</h3>
        {tools}
      </div>
      {children}
    </section>
  );
}

/** A small tool of a window. */
export function AiTool({
  label,
  icon: Icon,
  onClick,
}: {
  label: string;
  icon: LucideIcon;
  onClick: () => void;
}) {
  return (
    <Button
      variant="ghost"
      size="icon-xs"
      className="text-muted-foreground hover:text-ai"
      aria-label={label}
      title={label}
      onClick={onClick}
    >
      <Icon />
    </Button>
  );
}
