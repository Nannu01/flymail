import { useState } from "react";

import type { Person } from "@/features/mail/types";
import { initialsHue } from "@/lib/colors";
import { useSettings } from "@/lib/settings";
import { isTauri, protocolUrl } from "@/lib/tauri";
import { cn } from "@/lib/utils";

/** Addresses the backend has no picture for: rows that scroll back do not ask again. */
const missing = new Map<string, number>();
const ASK_AGAIN_MS = 10 * 60_000;

/** URL of the picture, or `null` if there is nothing to ask for. */
function usePicture(email: string): string | null {
  const { avatars } = useSettings().privacy;
  const sources = [avatars.gravatar, avatars.libravatar, avatars.bimi, avatars.favicon];
  if (!isTauri || !email.includes("@") || !sources.some(Boolean)) return null;
  // The enabled services are part of the URL, so a change also bypasses the WebView cache.
  const version = sources.map(Number).join("");
  return `${protocolUrl("flymail-avatar", encodeURIComponent(email))}?s=${version}`;
}

function isMissing(url: string): boolean {
  const at = missing.get(url);
  return at !== undefined && Date.now() - at < ASK_AGAIN_MS;
}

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
 * Sender avatar, always round (docs/UI_SPEC.md §7). The initials are always there; the picture, if any, covers them.
 */
export function SenderAvatar({
  person,
  picture,
  size = 36,
  className,
  style,
}: {
  person: Person;
  /** URL of a picture that is known to exist (a contact's own). */
  picture?: string;
  size?: number;
  className?: string;
  style?: React.CSSProperties;
}) {
  const hue = initialsHue(person.email);
  const byAddress = usePicture(person.email);
  const url = picture ?? byAddress;
  const [failed, setFailed] = useState<string | null>(null);
  const show = url !== null && failed !== url && !isMissing(url);
  return (
    <div
      aria-hidden
      className={cn(
        "avatar-initials relative flex shrink-0 items-center justify-center rounded-full font-display font-semibold select-none",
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
      {show && (
        <img
          src={url}
          alt=""
          draggable={false}
          onError={() => {
            missing.set(url, Date.now());
            setFailed(url);
          }}
          className="absolute inset-0 size-full rounded-[inherit] object-cover"
        />
      )}
    </div>
  );
}
