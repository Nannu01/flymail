import { accountColorCss } from "@/lib/colors";
import { cn } from "@/lib/utils";
import type { Account } from "@/features/mail/types";

export function AccountDot({ account, className }: { account: Account; className?: string }) {
  return (
    <span
      aria-hidden
      className={cn("inline-block size-2.5 shrink-0 rounded-full", className)}
      style={{ background: accountColorCss(account.color) }}
    />
  );
}

/** Account icon for the collapsed sidebar: colored circle with the first letter of the name. */
export function AccountBubble({ account, size = 28 }: { account: Account; size?: number }) {
  const color = accountColorCss(account.color);
  return (
    <span
      aria-hidden
      className="flex shrink-0 items-center justify-center rounded-full font-display text-xs font-semibold"
      style={{
        width: size,
        height: size,
        color,
        background: `color-mix(in oklch, ${color} 16%, transparent)`,
        boxShadow: `inset 0 0 0 1.5px color-mix(in oklch, ${color} 55%, transparent)`,
      }}
    >
      {account.label[0]}
    </span>
  );
}

export function AccountBadge({ account }: { account: Account }) {
  return (
    <span className="inline-flex h-6 items-center gap-1.5 rounded-full border px-2 text-xs text-muted-foreground">
      <AccountDot account={account} className="size-2" />
      {account.label}
    </span>
  );
}
