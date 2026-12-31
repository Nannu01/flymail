/** "Sposta in…", "Etichetta…" and "Cambia categoria…" (docs/UI_SPEC.md §4.3, §16). */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  AlarmClock,
  AlarmClockOff,
  Archive,
  Check,
  Folder,
  Inbox,
  Minus,
  OctagonAlert,
  Tag,
  Trash2,
} from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Choice } from "@/features/settings/choice";
import type { CategoryScope, ThreadAction } from "@/lib/bindings";
import { api } from "@/lib/tauri";

import { useMailActions } from "./actions";
import { CATEGORY_INFO, CATEGORY_ORDER, SCOPES } from "./categories";
import { findThread, mailKeys, useAccounts, useUserLabels } from "./data";
import { listController } from "./list-controller";
import { snoozeChoices, snoozeWhen } from "./snooze";
import { useMail, type Picker } from "./store";

const TITLES: Record<Picker["kind"], string> = {
  move: "Sposta in…",
  label: "Etichetta…",
  category: "Cambia categoria…",
  snooze: "Ricorda dopo…",
};

/** The account the choices are for, and what "Etichetta" means there. */
function useScope(picker: Picker | null) {
  const client = useQueryClient();
  const { accounts: known } = useAccounts();
  const accounts = new Set(
    picker?.threads.map(
      (id) => (listController.current?.thread(id) ?? findThread(client, id))?.accountId ?? null,
    ),
  );
  // Labels belong to one mailbox.
  const accountId = accounts.size === 1 ? [...accounts][0]! : null;
  // Outside Google a message is in one folder: labelling it means moving it.
  const folders = known.find((a) => a.id === accountId)?.provider !== "gmail";
  const kind = picker?.kind === "label" && accountId !== null && folders ? "move" : picker?.kind;
  return { accountId, folders, kind };
}

export function PickerDialog() {
  const picker = useMail((s) => s.picker);
  const { kind } = useScope(picker);
  const setPicker = useMail((s) => s.setPicker);
  return (
    <Dialog open={picker !== null} onOpenChange={(o) => !o && setPicker(null)}>
      <DialogContent className="gap-0 overflow-hidden p-0 sm:max-w-md" showCloseButton={false}>
        <DialogTitle className="px-4 pt-3.5 pb-2 text-sm font-medium">
          {kind && TITLES[kind]}
        </DialogTitle>
        <DialogDescription className="sr-only">
          Scegli una voce con le frecce e premi Invio.
        </DialogDescription>
        {picker && <Choices picker={picker} close={() => setPicker(null)} />}
      </DialogContent>
    </Dialog>
  );
}

const isPast = (at: number) => !(at > Date.now());

/** When the conversations come back: a few proposals, or any moment. */
function SnoozeChoices({ threads, close }: { threads: number[]; close: () => void }) {
  const client = useQueryClient();
  const actions = useMailActions();
  const [choices] = useState(() => snoozeChoices());
  const [custom, setCustom] = useState("");
  const waiting = threads.some((id) => {
    const t = listController.current?.thread(id) ?? findThread(client, id);
    return t !== undefined && t.snoozedUntil !== null && !t.reminded;
  });
  const choose = (at: number) => {
    if (isPast(at)) {
      toast.error("Scegli un momento futuro");
      return;
    }
    close();
    void actions.snooze(threads, at);
  };
  return (
    <>
      <Command>
        <CommandInput placeholder="Quando?" />
        <CommandList>
          <CommandEmpty>Scegli la data qui sotto.</CommandEmpty>
          <CommandGroup>
            {choices.map((c) => (
              <CommandItem key={c.label} onSelect={() => choose(c.at.getTime())}>
                <AlarmClock /> {c.label}
                <span className="ml-auto text-xs text-muted-foreground tabular">
                  {snoozeWhen(c.at.getTime())}
                </span>
              </CommandItem>
            ))}
            {waiting && (
              <CommandItem
                onSelect={() => {
                  close();
                  void actions.unsnooze(threads);
                }}
              >
                <AlarmClockOff /> Togli il promemoria
              </CommandItem>
            )}
          </CommandGroup>
        </CommandList>
      </Command>
      <form
        className="flex items-center gap-2 border-t px-3 py-2.5"
        onSubmit={(e) => {
          e.preventDefault();
          choose(new Date(custom).getTime());
        }}
      >
        <Input
          type="datetime-local"
          aria-label="Data e ora"
          className="h-8 flex-1"
          value={custom}
          onChange={(e) => setCustom(e.target.value)}
        />
        <Button type="submit" size="sm" disabled={custom === ""}>
          Ricorda
        </Button>
      </form>
    </>
  );
}

/** The category, and whether it holds for the next messages too. */
function CategoryChoices({ threads, close }: { threads: number[]; close: () => void }) {
  const actions = useMailActions();
  const [scope, setScope] = useState<CategoryScope>("similar");
  return (
    <>
      <Command>
        <CommandInput placeholder="Categoria" />
        <CommandList>
          <CommandGroup>
            {CATEGORY_ORDER.map((c) => {
              const { label, icon: Icon, tone } = CATEGORY_INFO[c];
              return (
                <CommandItem
                  key={c}
                  value={label}
                  onSelect={() => {
                    close();
                    void actions.categorize(threads, c, scope);
                  }}
                >
                  <Icon className={tone} strokeWidth={1.75} /> {label}
                </CommandItem>
              );
            })}
          </CommandGroup>
        </CommandList>
      </Command>
      <div className="flex items-center gap-2 border-t px-3 py-2.5">
        <span className="text-sm text-muted-foreground">Vale per</span>
        <Choice
          label="Vale per"
          className="h-8 min-w-0 flex-1"
          value={scope}
          options={SCOPES.map((s) => ({ value: s.scope, label: s.label }))}
          onChange={setScope}
        />
      </div>
    </>
  );
}

function Choices({ picker, close }: { picker: Picker; close: () => void }) {
  const actions = useMailActions();
  const { threads } = picker;
  const { accountId, folders, kind } = useScope(picker);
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

  if (kind === "snooze") return <SnoozeChoices threads={threads} close={close} />;
  if (kind === "category") return <CategoryChoices threads={threads} close={close} />;

  const count = new Map(used.map((u) => [u.label, u.threads]));
  return (
    <Command>
      <CommandInput placeholder={kind === "move" ? "Cerca una cartella" : "Cerca un'etichetta"} />
      <CommandList>
        <CommandEmpty>Nessun risultato</CommandEmpty>
        {kind === "move" && (
          <CommandGroup>
            <CommandItem value="Posta in arrivo" onSelect={() => run({ kind: "toInbox" })}>
              <Inbox className="text-primary" strokeWidth={1.75} /> Posta in arrivo
            </CommandItem>
            <CommandItem value="Archivio" onSelect={() => run({ kind: "archive" })}>
              <Archive className="text-success" strokeWidth={1.75} /> Archivio
            </CommandItem>
            <CommandItem value="Spam" onSelect={() => run({ kind: "spam" })}>
              <OctagonAlert className="text-spam" strokeWidth={1.75} /> Spam
            </CommandItem>
            <CommandItem value="Cestino" onSelect={() => run({ kind: "trash" })}>
              <Trash2 className="text-destructive" strokeWidth={1.75} /> Cestino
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
            <CommandGroup heading={folders ? "Cartelle" : "Etichette"}>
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
                    {folders ? (
                      <Folder strokeWidth={1.75} />
                    ) : (
                      <Tag strokeWidth={1.75} style={l.color ? { color: l.color } : undefined} />
                    )}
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
        {accountId !== null && !folders && labels.length === 0 && (
          <p className="px-4 py-3 text-sm text-muted-foreground">
            Questo account non ha ancora etichette. Quelle create su Gmail compaiono qui.
          </p>
        )}
      </CommandList>
    </Command>
  );
}
