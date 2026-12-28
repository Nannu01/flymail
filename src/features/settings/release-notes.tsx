/** What changed, version by version, in Settings → Aggiornamenti. */
import { ChevronDown } from "lucide-react";
import { useState } from "react";

import { Button } from "@/components/ui/button";
import { parseTokenExpiry as parseDate } from "@/lib/updates";
import { RELEASES, type NoteGroup, type Release } from "@/lib/release-notes";
import { cn } from "@/lib/utils";

const DATE = new Intl.DateTimeFormat("it-IT", { day: "numeric", month: "long", year: "numeric" });
const TONES: Record<string, string> = {
  Novità: "var(--primary)",
  Migliorie: "var(--success)",
  Cambiamenti: "var(--warning)",
  Correzioni: "var(--destructive)",
};
const FIRST = 3;

export function Notes({ groups }: { groups: NoteGroup[] }) {
  return (
    <div className="flex flex-col gap-3 select-text">
      {groups.map((g) => (
        <section key={g.title}>
          <h5 className="mb-1 flex items-center gap-2 text-xs font-semibold">
            <span
              aria-hidden
              className="size-2 rounded-full"
              style={{ background: TONES[g.title] ?? "var(--muted-foreground)" }}
            />
            {g.title}
          </h5>
          <ul className="flex list-disc flex-col gap-1 pl-6 text-sm leading-5 text-foreground/85 marker:text-muted-foreground">
            {g.notes.map((n) => (
              <li key={n.text}>
                {n.platforms.map((p) => (
                  <span
                    key={p}
                    className="mr-1.5 inline-block rounded-full bg-muted px-2 text-2xs leading-4.5 font-medium text-muted-foreground"
                  >
                    {p}
                  </span>
                ))}
                {n.text}
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

/** `current` is the version installed: open from the start. */
export function ReleaseNotes({ current }: { current: string | undefined }) {
  const [all, setAll] = useState(false);
  const shown = all ? RELEASES : RELEASES.slice(0, FIRST);
  return (
    <div className="border-b py-5" data-setting="Novità delle versioni">
      <h3 className="mb-2 text-sm font-medium">Novità delle versioni</h3>
      <div className="flex flex-col">
        {shown.map((r, i) => (
          <Version key={r.version} release={r} first={i === 0} installed={r.version === current} />
        ))}
      </div>
      {!all && RELEASES.length > FIRST && (
        <Button variant="ghost" size="sm" className="mt-1 -ml-2" onClick={() => setAll(true)}>
          Mostra le versioni precedenti
        </Button>
      )}
    </div>
  );
}

function Version({
  release: { version, date, groups },
  first,
  installed,
}: {
  release: Release;
  first: boolean;
  installed: boolean;
}) {
  const [open, setOpen] = useState(first);
  const day = parseDate(date);
  return (
    <div>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className="-mx-2 flex w-[calc(100%+1rem)] items-center gap-2 rounded-lg px-2 py-2 text-left text-sm hover:bg-hover"
      >
        <ChevronDown
          className={cn(
            "size-4 shrink-0 text-muted-foreground transition-transform",
            !open && "-rotate-90",
          )}
        />
        <span className="font-semibold tabular">{version}</span>
        {installed && (
          <span className="rounded-full bg-selection px-2 py-0.5 text-2xs font-medium text-primary">
            In uso
          </span>
        )}
        {day && <span className="ml-auto text-xs text-muted-foreground">{DATE.format(day)}</span>}
      </button>
      {open && (
        <div className="pt-1 pb-4 pl-6">
          <Notes groups={groups} />
        </div>
      )}
    </div>
  );
}
