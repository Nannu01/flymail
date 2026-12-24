/** Replaces the list header while conversations are selected (docs/UI_SPEC.md §4.1). */
import {
  Archive,
  FolderInput,
  Inbox,
  Mail,
  MailOpen,
  Star,
  Tag,
  Trash2,
  X,
  type LucideIcon,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { ThreadAction } from "@/lib/bindings";

import { useMailActions } from "./actions";
import { listController } from "./list-controller";
import { useMail } from "./store";
import type { FolderRole } from "./types";

export function BulkBar({ role }: { role: FolderRole }) {
  const checked = useMail((s) => s.checked);
  const setChecked = useMail((s) => s.setChecked);
  const setPicker = useMail((s) => s.setPicker);
  const actions = useMailActions();
  const ids = [...checked];
  const run = (action: ThreadAction) => () => void actions.run(ids, action);
  const away = role === "trash" || role === "spam";
  const picked = ids.map((id) => listController.current?.thread(id));
  const anyUnread = picked.some((t) => t?.unread);
  const allStarred = picked.every((t) => t?.starred);

  const buttons: { label: string; icon: LucideIcon; onClick: () => void }[] = [
    away
      ? { label: "Riporta in arrivo", icon: Inbox, onClick: run({ kind: "toInbox" }) }
      : { label: "Archivia", icon: Archive, onClick: run({ kind: "archive" }) },
    ...(role === "trash"
      ? []
      : [{ label: "Cestina", icon: Trash2, onClick: run({ kind: "trash" }) }]),
    {
      label: anyUnread ? "Segna come lette" : "Segna come non lette",
      icon: anyUnread ? MailOpen : Mail,
      onClick: run({ kind: anyUnread ? "read" : "unread" }),
    },
    {
      label: allStarred ? "Togli speciale" : "Speciale",
      icon: Star,
      onClick: run({ kind: allStarred ? "unstar" : "star" }),
    },
    {
      label: "Sposta in…",
      icon: FolderInput,
      onClick: () => setPicker({ kind: "move", threads: ids }),
    },
    {
      label: "Etichetta…",
      icon: Tag,
      onClick: () => setPicker({ kind: "label", threads: ids }),
    },
  ];

  return (
    <div
      role="toolbar"
      aria-label="Azioni sulla selezione"
      className="flex shrink-0 flex-col gap-2 px-3 pt-3.5 pb-3"
    >
      <div className="flex items-center gap-2">
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Deseleziona tutto (Esc)"
          onClick={() => setChecked([], null)}
        >
          <X />
        </Button>
        <span aria-live="polite" className="font-display text-lg font-semibold tabular">
          {ids.length === 1 ? "1 selezionata" : `${ids.length.toLocaleString("it-IT")} selezionate`}
        </span>
        <Button
          variant="ghost"
          size="xs"
          className="ml-auto text-muted-foreground"
          onClick={() => setChecked(listController.current?.ids() ?? [])}
        >
          Seleziona tutte
        </Button>
      </div>
      <div className="flex items-center gap-1">
        {buttons.map(({ label, icon: Icon, onClick }) => (
          <Tooltip key={label}>
            <TooltipTrigger asChild>
              <Button variant="ghost" size="icon-sm" aria-label={label} onClick={onClick}>
                <Icon className="size-[18px]" strokeWidth={1.75} />
              </Button>
            </TooltipTrigger>
            <TooltipContent>{label}</TooltipContent>
          </Tooltip>
        ))}
      </div>
    </div>
  );
}
