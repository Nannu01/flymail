/** The video call of an event: a new Google Meet, or a link from elsewhere. */
import { Check, Copy, Link2, Video, X } from "lucide-react";
import { useState } from "react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import type { Call } from "@/lib/bindings";
import { openExternal } from "@/lib/tauri";

import { callName, validCall } from "./fields";

export function CallField({
  value,
  meet,
  saved,
  onChange,
}: {
  value: Call | null;
  /** The calendar can make a Google Meet. */
  meet: boolean;
  /** The link the event already has: shown, not typed. */
  saved: string | null;
  onChange: (call: Call | null) => void;
}) {
  const [copied, setCopied] = useState(false);
  if (value === null)
    return (
      <div className="flex flex-wrap gap-1.5">
        {meet && (
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => onChange({ kind: "meet" })}
          >
            <Video className="text-primary" /> Aggiungi Google Meet
          </Button>
        )}
        <Button
          type="button"
          variant={meet ? "ghost" : "outline"}
          size="sm"
          onClick={() => onChange({ kind: "link", url: "" })}
        >
          <Link2 /> {meet ? "Altro link" : "Aggiungi una videochiamata"}
        </Button>
      </div>
    );

  const remove = (
    <Button
      type="button"
      variant="ghost"
      size="icon-sm"
      aria-label="Togli la videochiamata"
      title="Togli la videochiamata"
      className="text-muted-foreground"
      onClick={() => onChange(null)}
    >
      <X />
    </Button>
  );
  if (value.kind === "link" && value.url !== saved)
    return (
      <div className="flex flex-col gap-1">
        <div className="flex items-center gap-1">
          <Input
            autoFocus={value.url === ""}
            type="url"
            aria-label="Link della videochiamata"
            placeholder="https://…"
            value={value.url}
            onChange={(e) => onChange({ kind: "link", url: e.target.value })}
          />
          {remove}
        </div>
        {value.url !== "" && !validCall(value) && (
          <p className="text-xs text-destructive">Il link deve iniziare con https://</p>
        )}
      </div>
    );
  return (
    <div className="flex items-center gap-1 rounded-md border py-1 pr-1 pl-3">
      <div className="min-w-0 flex-1 text-sm">
        {value.kind === "meet" ? (
          <>
            Google Meet
            <span className="block text-xs text-muted-foreground">
              Google crea il link quando salvi
            </span>
          </>
        ) : (
          <>
            {callName(value.url)}
            <button
              type="button"
              title={value.url}
              className="block max-w-full truncate text-xs text-primary hover:underline"
              onClick={() => openExternal(value.url)}
            >
              {value.url.replace(/^https:\/\//, "")}
            </button>
          </>
        )}
      </div>
      {value.kind === "link" && (
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          aria-label="Copia il link"
          title="Copia il link"
          className="text-muted-foreground"
          onClick={() => {
            void navigator.clipboard.writeText(value.url).then(() => setCopied(true));
          }}
        >
          {copied ? <Check className="text-success" /> : <Copy />}
        </Button>
      )}
      {remove}
    </div>
  );
}
