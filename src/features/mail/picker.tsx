/** "Sposta in…", "Etichetta…" and "Cambia categoria…" (docs/UI_SPEC.md §4.3, §16). */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Archive, Check, Inbox, Minus, OctagonAlert, Tag, Trash2 } from "lucide-react";
import { toast } from "sonner";

import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import type { ThreadAction } from "@/lib/bindings";
import { api } from "@/lib/tauri";

import { useMailActions } from "./actions";
import { CATEGORY_INFO, CATEGORY_ORDER } from "./categories";
import { findThread, invalidateMail, mailKeys, useUserLabels } from "./data";
import { listController } from "./list-controller";
import { useMail, type Picker } from "./store";

const TITLES: Record<Picker["kind"], string> = {
  move: "Sposta in…",
  label: "Etichetta…",
  category: "Cambia categoria…",
};

export function PickerDialog() {
  const picker = useMail((s) => s.picker);
  const setPicker = useMail((s) => s.setPicker);
  return (
    <Dialog open={picker !== null} onOpenChange={(o) => !o && setPicker(null)}>
      <DialogContent className="gap-0 overflow-hidden p-0 sm:max-w-md" showCloseButton={false}>
        <DialogTitle className="px-4 pt-3.5 pb-2 text-sm font-medium">
          {picker && TITLES[picker.kind]}
        </DialogTitle>
        <DialogDescription className="sr-only">
          Scegli una voce con le frecce e premi Invio.
        </DialogDescription>
        {picker && <Choices picker={picker} close={() => setPicker(null)} />}
      </DialogContent>
    </Dialog>
  );
}

function Choices({ picker, close }: { picker: Picker; close: () => void }) {
  const client = useQueryClient();
  const actions = useMailActions();
  const { kind, threads } = picker;
  const accounts = new Set(
    threads.map(
      (id) => (listController.current?.thread(id) ?? findThread(client, id))?.accountId ?? null,
    ),
  );
  // Labels belong to one mailbox.
  const accountId = accounts.size === 1 ? [...accounts][0]! : null;
  const labels = useUserLabels(accountId);
  const { data: used = [] } = useQuery({
    queryKey: mailKeys.labels(threads),
    queryFn: () => api.actions.labels(threads),
    enabled: kind === "label",
  });
  const run = (action: ThreadAction) => {
    close();
    void actions.run(threads, action);
  };

  if (kind === "category") {
    return (
      <Command>
        <CommandInput placeholder="Categoria" />
        <CommandList>
          <CommandGroup>
            {CATEGORY_ORDER.map((c) => {
              const { label, icon: Icon } = CATEGORY_INFO[c];
              return (
                <CommandItem
                  key={c}
                  value={label}
                  onSelect={async () => {
                    close();
                    try {
                      for (const id of threads) await api.mail.setThreadCategory(id, c, "message");
                      toast.success(`Spostato in ${label}`);
                    } catch {
                      toast.error("Non è stato possibile cambiare la categoria");
                    }
                    invalidateMail(client);
                  }}
                >
                  <Icon strokeWidth={1.75} /> {label}
                </CommandItem>
              );
            })}
          </CommandGroup>
        </CommandList>
      </Command>
    );
  }

  const count = new Map(used.map((u) => [u.label, u.threads]));
  return (
    <Command>
      <CommandInput placeholder={kind === "move" ? "Cerca una cartella" : "Cerca un'etichetta"} />
      <CommandList>
        <CommandEmpty>Nessun risultato</CommandEmpty>
        {kind === "move" && (
          <CommandGroup>
            <CommandItem value="Posta in arrivo" onSelect={() => run({ kind: "toInbox" })}>
              <Inbox strokeWidth={1.75} /> Posta in arrivo
            </CommandItem>
            <CommandItem value="Archivio" onSelect={() => run({ kind: "archive" })}>
              <Archive strokeWidth={1.75} /> Archivio
            </CommandItem>
            <CommandItem value="Spam" onSelect={() => run({ kind: "spam" })}>
              <OctagonAlert strokeWidth={1.75} /> Spam
            </CommandItem>
            <CommandItem value="Cestino" onSelect={() => run({ kind: "trash" })}>
              <Trash2 strokeWidth={1.75} /> Cestino
            </CommandItem>
          </CommandGroup>
        )}
        {accountId === null ? (
          <p className="px-4 py-3 text-sm text-muted-foreground">
            Le etichette sono diverse per ogni account: seleziona conversazioni dello stesso
            account.
          </p>
        ) : (
          labels.length > 0 && (
            <CommandGroup heading="Etichette">
              {labels.map((l) => {
                const n = count.get(l.remoteId) ?? 0;
                const all = n === threads.length;
                return (
                  <CommandItem
                    key={l.id}
                    value={l.name}
                    onSelect={() =>
                      run(
                        kind === "move"
                          ? { kind: "moveTo", label: l.remoteId }
                          : { kind: all ? "removeLabel" : "addLabel", label: l.remoteId },
                      )
                    }
                  >
                    <Tag strokeWidth={1.75} style={l.color ? { color: l.color } : undefined} />
                    {l.name}
                    {kind === "label" && n > 0 && (
                      <span
                        className="ml-auto"
                        aria-label={all ? "Presente" : "Presente in alcune"}
                      >
                        {all ? <Check /> : <Minus />}
                      </span>
                    )}
                  </CommandItem>
                );
              })}
            </CommandGroup>
          )
        )}
        {accountId !== null && labels.length === 0 && (
          <p className="px-4 py-3 text-sm text-muted-foreground">
            Questo account non ha ancora etichette. Quelle create su Gmail compaiono qui.
          </p>
        )}
      </CommandList>
    </Command>
  );
}
