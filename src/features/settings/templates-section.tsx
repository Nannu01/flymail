/** Settings → Modelli (docs/UI_SPEC.md §9.2). */
import { useQueryClient } from "@tanstack/react-query";
import { Paperclip } from "lucide-react";
import { useRef, useState } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { composeKeys, useTemplates } from "@/features/compose/data";
import { attach, totalSize } from "@/features/compose/attach";
import { FileChips } from "@/features/compose/files";
import { VARIABLES } from "@/features/compose/templates";
import type { Template_Serialize } from "@/lib/bindings";
import { api } from "@/lib/tauri";

import { ConfirmDelete, Library, TextBox } from "./library";

const EMPTY: Template_Serialize = {
  id: 0,
  name: "",
  subject: "",
  bodyHtml: "<p></p>",
  attachments: [],
  accountId: null,
};

export function TemplatesSection() {
  const templates = useTemplates();
  const [picked, setPicked] = useState<number | null>(null);
  const [adding, setAdding] = useState(false);
  const current = adding ? EMPTY : (templates.find((t) => t.id === picked) ?? templates[0]);
  return (
    <div>
      <p className="mb-4 text-sm text-muted-foreground">
        Testi pronti da inserire mentre scrivi, con il pulsante “Modelli” o il tasto <code>/</code>.
        Le parti come{" "}
        {VARIABLES.map((v, i) => (
          <span key={v}>
            {i > 0 && ", "}
            <code className="rounded bg-hover px-1 text-xs">{`{{${v}}}`}</code>
          </span>
        ))}{" "}
        si compilano da sole; le altre restano evidenziate.
      </p>
      <Library
        items={templates}
        selected={adding ? 0 : (current?.id ?? null)}
        onSelect={(id) => {
          setAdding(false);
          setPicked(id);
        }}
        addLabel="Nuovo modello"
        onAdd={() => setAdding(true)}
      />
      {current && (
        <TemplateEditor
          key={current.id}
          template={current}
          onSaved={(id) => {
            setAdding(false);
            setPicked(id);
          }}
        />
      )}
    </div>
  );
}

function TemplateEditor({
  template,
  onSaved,
}: {
  template: Template_Serialize;
  onSaved: (id: number | null) => void;
}) {
  const client = useQueryClient();
  const [value, setValue] = useState(template);
  const [confirming, setConfirming] = useState(false);
  const file = useRef<HTMLInputElement>(null);
  const changed = JSON.stringify(value) !== JSON.stringify(template);
  const reload = () => client.invalidateQueries({ queryKey: composeKeys.templates });

  const save = async () => {
    try {
      const id = await api.compose.saveTemplate(value);
      await reload();
      onSaved(id);
      toast.success("Modello salvato", { duration: 1500 });
    } catch {
      toast.error("Non è stato possibile salvare il modello");
    }
  };
  const remove = async () => {
    try {
      await api.compose.deleteTemplate(template.id);
      await reload();
      onSaved(null);
    } catch {
      toast.error("Non è stato possibile eliminare il modello");
    }
  };

  return (
    <div className="flex flex-col gap-3">
      <div className="grid grid-cols-[5rem_1fr] items-center gap-y-2">
        <Label htmlFor="template-name">Nome</Label>
        <Input
          id="template-name"
          value={value.name}
          autoFocus={template.id === 0}
          onChange={(e) => setValue({ ...value, name: e.target.value })}
        />
        <Label htmlFor="template-subject">Oggetto</Label>
        <Input
          id="template-subject"
          value={value.subject}
          placeholder="Facoltativo"
          onChange={(e) => setValue({ ...value, subject: e.target.value })}
        />
      </div>
      <TextBox
        label="Testo del modello"
        placeholder="Ciao {{nome}}, …"
        html={template.bodyHtml}
        onChange={(bodyHtml) => setValue((v) => ({ ...v, bodyHtml }))}
      />
      <FileChips
        files={value.attachments}
        onRemove={(f) =>
          setValue((v) => ({ ...v, attachments: v.attachments.filter((x) => x !== f) }))
        }
      />
      <div className="flex items-center gap-2">
        <Button size="sm" disabled={!changed || !value.name.trim()} onClick={() => void save()}>
          Salva
        </Button>
        <Button size="sm" variant="outline" onClick={() => file.current?.click()}>
          <Paperclip /> Allega file
        </Button>
        <input
          ref={file}
          type="file"
          multiple
          hidden
          onChange={(e) => {
            void attach([...(e.target.files ?? [])], totalSize(value.attachments), (f) =>
              setValue((v) => ({ ...v, attachments: [...v.attachments, f] })),
            );
            e.target.value = "";
          }}
        />
        {template.id === 0 ? (
          <Button size="sm" variant="ghost" onClick={() => onSaved(null)}>
            Annulla
          </Button>
        ) : (
          <Button
            size="sm"
            variant="ghost"
            className="ml-auto text-destructive"
            onClick={() => setConfirming(true)}
          >
            Elimina
          </Button>
        )}
      </div>
      <ConfirmDelete
        name={template.name}
        open={confirming}
        onClose={() => setConfirming(false)}
        onConfirm={() => void remove()}
      />
    </div>
  );
}
