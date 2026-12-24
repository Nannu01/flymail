/** The attachments of a message or a template, as removable chips. */
import { X } from "lucide-react";

import { kindOf, formatSize } from "@/lib/attachments";
import type { DraftFile_Serialize } from "@/lib/bindings";
import { AttachmentTile } from "@/components/mail/attachment";

export function FileChips({
  files,
  onRemove,
}: {
  files: DraftFile_Serialize[];
  onRemove: (f: DraftFile_Serialize) => void;
}) {
  if (files.length === 0) return null;
  return (
    <ul aria-label="Allegati" className="flex max-h-24 flex-wrap gap-1.5 overflow-y-auto">
      {files.map((f) => (
        <li
          key={f.key}
          className="flex h-9 max-w-60 items-center gap-2 rounded-lg border bg-hover pr-1 pl-1.5 text-xs"
        >
          <AttachmentTile kind={kindOf(f.filename, f.mime)} filename={f.filename} size={24} />
          <span className="truncate" title={f.filename}>
            {f.filename}
          </span>
          <span className="shrink-0 text-muted-foreground tabular">{formatSize(f.size)}</span>
          <button
            type="button"
            aria-label={`Togli ${f.filename}`}
            onClick={() => onRemove(f)}
            className="flex size-6 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-border hover:text-foreground"
          >
            <X className="size-3.5" />
          </button>
        </li>
      ))}
    </ul>
  );
}
