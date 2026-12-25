/** Settings → Scorciatoie (docs/UI_SPEC.md §16): the list, and a click to change a key. */
import { RotateCcw } from "lucide-react";
import { useEffect, useState } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { Kbd } from "@/components/ui/kbd";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import {
  conflict,
  displayKeys,
  keyOf,
  keysFor,
  SHORTCUT_IDS,
  SHORTCUTS,
  type ShortcutId,
  type ShortcutScope,
} from "@/lib/shortcuts";

const SCOPES: { scope: ShortcutScope; hint: string }[] = [
  { scope: "Globale", hint: "Ovunque nell'app." },
  { scope: "Lista", hint: "Sulla conversazione aperta o su quelle selezionate." },
  { scope: "Lettura", hint: "Con una conversazione aperta." },
  { scope: "Calendario", hint: "Nella sezione Calendario." },
  { scope: "Contatti", hint: "Nella sezione Contatti." },
  { scope: "Composizione", hint: "Mentre scrivi un messaggio." },
];

export function ShortcutsSection() {
  const { custom } = useSettings().shortcuts;
  const { setShortcuts } = useUpdateSettings();
  const [recording, setRecording] = useState<ShortcutId | null>(null);

  useEffect(() => {
    if (!recording) return;
    const stop = () => setRecording(null);
    // On the window and in capture: before the dialog closes on Escape.
    const onKey = (e: KeyboardEvent) => {
      const keys = keyOf(e);
      e.preventDefault();
      e.stopImmediatePropagation();
      if (keys === null) return;
      const writing = SHORTCUTS[recording].scope === "Composizione";
      if (writing && !keys.startsWith("mod+") && keys !== "escape") {
        toast.error("Mentre scrivi serve un tasto con ⌘ o Ctrl");
        return;
      }
      const other = conflict(recording, keys, custom);
      if (other) {
        toast.error(`${displayKeys(keys)} è già usato per “${SHORTCUTS[other].label}”`);
        return;
      }
      const rest = custom.filter((c) => c.action !== recording);
      const same = (SHORTCUTS[recording].keys as readonly string[]).includes(keys);
      setShortcuts(same ? rest : [...rest, { action: recording, keys }]);
      stop();
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("pointerdown", stop);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("pointerdown", stop);
    };
  }, [recording, custom, setShortcuts]);

  return (
    <div className="flex flex-col gap-7">
      <p className="text-sm text-muted-foreground">
        Fai clic su una scorciatoia e premi i nuovi tasti. I tasti senza ⌘ o Ctrl non valgono mentre
        scrivi.
      </p>
      {SCOPES.map(({ scope, hint }) => (
        <section key={scope} aria-label={scope}>
          <h3 className="text-sm font-semibold">{scope}</h3>
          <p className="mb-1.5 text-xs text-muted-foreground">{hint}</p>
          <ul>
            {SHORTCUT_IDS.filter((id) => SHORTCUTS[id].scope === scope).map((id) => {
              const changed = custom.some((c) => c.action === id);
              return (
                <li key={id} className="flex h-10 items-center gap-2 border-b last:border-b-0">
                  <span className="min-w-0 flex-1 truncate text-sm">{SHORTCUTS[id].label}</span>
                  {changed && (
                    <Button
                      variant="ghost"
                      size="icon-xs"
                      aria-label={`Ripristina ${SHORTCUTS[id].label}`}
                      title="Ripristina"
                      onClick={() => setShortcuts(custom.filter((c) => c.action !== id))}
                    >
                      <RotateCcw />
                    </Button>
                  )}
                  <button
                    aria-label={`Cambia la scorciatoia per ${SHORTCUTS[id].label}`}
                    onClick={() => setRecording(id)}
                    className="flex h-7 min-w-24 items-center justify-end gap-1.5 rounded-lg px-1.5 hover:bg-hover"
                  >
                    {recording === id ? (
                      <span className="text-xs font-medium text-primary">Premi i tasti…</span>
                    ) : (
                      keysFor(id, custom).map((k) => <Kbd key={k}>{displayKeys(k)}</Kbd>)
                    )}
                  </button>
                </li>
              );
            })}
            {scope === "Globale" && (
              <li className="flex h-10 items-center gap-2 text-sm">
                <span className="flex-1">Vai all'account 1–9, o a tutti gli account</span>
                <Kbd>{displayKeys("mod+1")}</Kbd> <Kbd>{displayKeys("mod+0")}</Kbd>
              </li>
            )}
          </ul>
        </section>
      ))}
      {custom.length > 0 && (
        <Button variant="outline" size="sm" className="self-start" onClick={() => setShortcuts([])}>
          Ripristina tutte
        </Button>
      )}
    </div>
  );
}
