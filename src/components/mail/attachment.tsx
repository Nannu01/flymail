import { Download, Eye, Share2 } from "lucide-react";

import { Button } from "@/components/ui/button";
import {
  KIND_INFO,
  extensionOf,
  formatSize,
  kindColors,
  middleTruncate,
  type AttachmentKind,
} from "@/lib/attachments";
import { isPhone } from "@/lib/platform";
import { cn } from "@/lib/utils";
import type { AttachmentPreview } from "@/features/mail/types";

/** Square tile with a tinted background and the kind's icon (docs/UI_SPEC.md §6). */
export function AttachmentTile({
  kind,
  filename,
  size = 36,
}: {
  kind: AttachmentKind;
  filename?: string;
  size?: number;
}) {
  const { icon: Icon } = KIND_INFO[kind];
  const { solid, tint } = kindColors(kind);
  const ext = filename ? extensionOf(filename) : "";
  return (
    <div
      className="relative flex shrink-0 items-center justify-center rounded-[10px]"
      style={{ width: size, height: size, background: tint, color: solid }}
    >
      <Icon style={{ width: size * 0.5, height: size * 0.5 }} strokeWidth={1.75} />
      {ext && size >= 32 && (
        <span
          className="absolute -right-1 -bottom-1 rounded-full px-1 text-[9px] leading-[14px] font-semibold uppercase text-white"
          style={{ background: solid }}
        >
          {ext.slice(0, 4)}
        </span>
      )}
    </div>
  );
}

/** Small chip shown under a thread in the list. */
export function AttachmentChip({ attachment }: { attachment: AttachmentPreview }) {
  const { icon: Icon } = KIND_INFO[attachment.kind];
  const { solid } = kindColors(attachment.kind);
  return (
    <span
      className="inline-flex h-6 max-w-[11rem] items-center gap-1.5 rounded-full border bg-island px-2 text-2xs text-foreground/80"
      title={`${attachment.name} · ${formatSize(attachment.size)}`}
    >
      <Icon className="size-3.5 shrink-0" style={{ color: solid }} strokeWidth={2} />
      <span className="truncate">{middleTruncate(attachment.name, 18)}</span>
    </span>
  );
}

/** Card in the reading pane and in the composer. */
export function AttachmentCard({
  attachment,
  className,
  onPreview,
  onSave,
  onShare,
}: {
  attachment: AttachmentPreview;
  className?: string;
  onPreview?: () => void;
  onSave?: () => void;
  onShare?: () => void;
}) {
  const info = KIND_INFO[attachment.kind];
  const program = attachment.kind === "executable";
  return (
    <div
      className={cn(
        "group flex w-60 items-center gap-3 rounded-[10px] border bg-island p-2.5 pr-2 transition-colors hover:bg-hover phone:w-full phone:pr-1",
        className,
      )}
      aria-label={`${info.label}, ${attachment.name}, ${formatSize(attachment.size)}`}
      // On a phone the whole card opens the file: there is nothing to hover.
      onClick={isPhone ? onPreview : undefined}
    >
      <AttachmentTile kind={attachment.kind} filename={attachment.name} />
      <div className="min-w-0 flex-1">
        <div className="truncate text-sm font-medium" title={attachment.name}>
          {middleTruncate(attachment.name, 24)}
        </div>
        <div
          className={cn("text-xs tabular", program ? "text-destructive" : "text-muted-foreground")}
        >
          {program ? "Programma: aprilo solo se lo aspettavi" : info.label} ·{" "}
          {formatSize(attachment.size)}
        </div>
      </div>
      <div
        className="flex opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100 phone:opacity-100"
        onClick={(e) => e.stopPropagation()}
      >
        {onPreview && !isPhone && (
          <Button variant="ghost" size="icon-xs" aria-label="Anteprima" onClick={onPreview}>
            <Eye />
          </Button>
        )}
        {onShare && (
          <Button variant="ghost" size="icon-xs" aria-label="Condividi" onClick={onShare}>
            <Share2 />
          </Button>
        )}
        {onSave && (
          <Button variant="ghost" size="icon-xs" aria-label="Salva" onClick={onSave}>
            <Download />
          </Button>
        )}
      </div>
    </div>
  );
}
