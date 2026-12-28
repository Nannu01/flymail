/** The list of saved texts, shared by Firme and Modelli. */
import type { Editor } from "@tiptap/core";
import { Plus } from "lucide-react";
import { useState } from "react";

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { EditorToolbar, RichEditor } from "@/features/compose/rich-editor";
import { cn } from "@/lib/utils";

export function Library({
  items,
  selected,
  onSelect,
  addLabel,
  onAdd,
}: {
  items: { id: number; name: string }[];
  selected: number | null;
  onSelect: (id: number) => void;
  addLabel: string;
  onAdd: () => void;
}) {
  return (
    <div className="strip mb-4 flex flex-wrap gap-1.5">
      {items.map((i) => (
        <button
          key={i.id}
          aria-pressed={i.id === selected}
          onClick={() => onSelect(i.id)}
          className={cn(
            "h-8 max-w-56 truncate rounded-full border px-3 text-sm",
            i.id === selected ? "border-transparent bg-selection font-medium" : "hover:bg-hover",
          )}
        >
          {i.name}
        </button>
      ))}
      <Button variant="ghost" size="sm" className="rounded-full" onClick={onAdd}>
        <Plus /> {addLabel}
      </Button>
    </div>
  );
}

/** The editor with its toolbar, in a box. */
export function TextBox({
  html,
  onChange,
  label,
  placeholder,
}: {
  html: string;
  onChange: (html: string) => void;
  label: string;
  placeholder: string;
}) {
  const [editor, setEditor] = useState<Editor | null>(null);
  return (
    <div className="rounded-xl border">
      <div className="border-b px-2 py-1">
        <EditorToolbar editor={editor} />
      </div>
      <RichEditor
        html={html}
        onChange={onChange}
        onReady={setEditor}
        label={label}
        placeholder={placeholder}
        className="max-h-80 min-h-36 overflow-y-auto px-3 py-2.5 text-sm"
      />
    </div>
  );
}

export function ConfirmDelete({
  name,
  open,
  onClose,
  onConfirm,
}: {
  name: string;
  open: boolean;
  onClose: () => void;
  onConfirm: () => void;
}) {
  return (
    <AlertDialog open={open} onOpenChange={(o) => !o && onClose()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>Eliminare “{name}”?</AlertDialogTitle>
          <AlertDialogDescription>
            I messaggi già scritti non cambiano. L'eliminazione non si può annullare.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Annulla</AlertDialogCancel>
          <AlertDialogAction variant="destructive" onClick={onConfirm}>
            Elimina
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
