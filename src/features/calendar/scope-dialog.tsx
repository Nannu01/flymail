/** "Solo questo · Questo e i successivi · Tutti", or a plain confirmation. */
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogTitle,
} from "@/components/ui/dialog";
import type { Scope } from "@/lib/bindings";

import { useCalendar } from "./store";

const LABELS: Record<Scope, string> = {
  one: "Solo questo",
  following: "Questo e i successivi",
  all: "Tutti",
};

export function ScopeDialog() {
  const q = useCalendar((s) => s.question);
  return (
    <Dialog open={q !== null} onOpenChange={(o) => !o && q?.answer(null)}>
      {q && (
        <DialogContent showCloseButton={false} className="gap-3 sm:max-w-sm">
          <DialogTitle className="text-base">{q.title}</DialogTitle>
          <DialogDescription>{q.text}</DialogDescription>
          {q.choices.length > 1 ? (
            <div className="flex flex-col gap-2 pt-1">
              {q.choices.map((c) => (
                <Button
                  key={c}
                  variant="outline"
                  className={q.destructive ? "hover:text-destructive" : undefined}
                  onClick={() => q.answer(c)}
                >
                  {LABELS[c]}
                </Button>
              ))}
              <Button variant="ghost" onClick={() => q.answer(null)}>
                Annulla
              </Button>
            </div>
          ) : (
            <DialogFooter>
              <Button variant="ghost" onClick={() => q.answer(null)}>
                Annulla
              </Button>
              <Button
                variant={q.destructive ? "destructive" : "default"}
                onClick={() => q.answer(q.choices[0]!)}
              >
                {q.confirm ?? "Continua"}
              </Button>
            </DialogFooter>
          )}
        </DialogContent>
      )}
    </Dialog>
  );
}
