import { initialsHue } from "@/lib/colors";
import { cn } from "@/lib/utils";
import type { Person } from "@/features/mail/types";

function initials(name: string): string {
  const parts = name
    .replace(/[^\p{L}\p{N} ]/gu, " ")
    .trim()
    .split(/\s+/);
  const first = parts[0]?.[0] ?? "?";
  const second = parts.length > 1 ? (parts[parts.length - 1]?.[0] ?? "") : "";
  return (first + second).toUpperCase();
}

/**
 * Sender avatar: people are round, brands and services are rounded squares
 * (docs/UI_SPEC.md §7). Phase 1 shows initials; real images arrive in phase 2.
 */
export function SenderAvatar({
  person,
  size = 36,
  className,
  style,
}: {
  person: Person;
  size?: number;
  className?: string;
  style?: React.CSSProperties;
}) {
  const hue = initialsHue(person.email);
  return (
    <div
      aria-hidden
      className={cn(
        "avatar-initials flex shrink-0 items-center justify-center font-display font-semibold select-none",
        person.brand ? "rounded-[10px]" : "rounded-full",
        className,
      )}
      style={{
        width: size,
        height: size,
        fontSize: Math.round(size * 0.36),
        ...({ "--avatar-h": hue } as React.CSSProperties),
        ...style,
      }}
    >
      {initials(person.name)}
    </div>
  );
}
