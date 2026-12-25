import { accountColorCss, accountInkCss } from "@/lib/colors";
import { cn } from "@/lib/utils";
import type { Account } from "@/features/mail/types";

import { ACCOUNT_ICONS } from "./account-icons";

export function AccountDot({ account, className }: { account: Account; className?: string }) {
  return (
    <span
      aria-hidden
      className={cn("inline-block size-2.5 shrink-0 rounded-full", className)}
      style={{ background: accountColorCss(account.color) }}
    />
  );
}

/** The picture an account shows, if any (docs/UI_SPEC.md §7). */
function accountPicture(a: Account): string | null {
  if (a.icon === "photo") return a.photo ?? a.providerPhoto;
  return a.icon === "auto" ? a.providerPhoto : null;
}

/** The account in a circle: its picture (with a ring of its color), an icon or the initial. */
export function AccountBubble({ account, size = 28 }: { account: Account; size?: number }) {
  const picture = accountPicture(account);
  const color = accountColorCss(account.color);
  if (picture)
    return (
      <img
        src={picture}
        alt=""
        draggable={false}
        className="shrink-0 rounded-full object-cover"
        style={{
          width: size,
          height: size,
          padding: size < 24 ? 1 : 1.5,
          border: `${size < 24 ? 1.5 : 2}px solid ${color}`,
        }}
      />
    );
  const Icon = ACCOUNT_ICONS.find((i) => `icon:${i.id}` === account.icon)?.icon;
  return (
    <span
      aria-hidden
      className="flex shrink-0 items-center justify-center rounded-full font-display font-semibold"
      style={{
        width: size,
        height: size,
        fontSize: Math.max(9, Math.round(size * 0.43)),
        color: accountInkCss(account.color),
        background: color,
      }}
    >
      {Icon ? (
        <Icon style={{ width: size * 0.58, height: size * 0.58 }} strokeWidth={2} />
      ) : (
        (account.label[0] ?? "?").toUpperCase()
      )}
    </span>
  );
}

export function AccountBadge({ account }: { account: Account }) {
  return (
    <span className="inline-flex h-6 items-center gap-1.5 rounded-full border pr-2 pl-1 text-xs text-muted-foreground">
      <AccountBubble account={account} size={16} />
      {account.label}
    </span>
  );
}
