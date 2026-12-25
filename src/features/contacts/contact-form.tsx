/** A contact's card, to write or to correct. */
import { useQueryClient } from "@tanstack/react-query";
import { Loader2, Minus, Plus } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { isEmail } from "@/features/compose/addresses";
import { useAccounts } from "@/features/mail/data";
import type { CommandError, ContactFields_Serialize } from "@/lib/bindings";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { invalidateContacts, useBooks } from "./data";
import { NO_FIELDS } from "./fields";
import { labelText, type Contact } from "./people";

type Fields = ContactFields_Serialize;
type ListKey = "emails" | "phones" | "addresses";

const LISTS: { key: ListKey; title: string; labels: string[]; placeholder: string }[] = [
  {
    key: "emails",
    title: "Email",
    labels: ["home", "work", "other"],
    placeholder: "nome@esempio.it",
  },
  {
    key: "phones",
    title: "Telefono",
    labels: ["mobile", "home", "work", "other"],
    placeholder: "+39 333 1234567",
  },
  {
    key: "addresses",
    title: "Indirizzo",
    labels: ["home", "work", "other"],
    placeholder: "Via Roma 1, Torino",
  },
];

export function ContactForm({
  contact,
  start,
  onDone,
}: {
  contact: Contact | null;
  start: { email?: string; name?: string };
  /** With the saved contact, or nothing if it was given up. */
  onDone: (id: number | null) => void;
}) {
  const client = useQueryClient();
  const books = useBooks().filter((b) => !b.readOnly);
  const { accounts } = useAccounts();
  const [fields, setFields] = useState<Fields>(() => {
    if (contact) return contact.fields;
    const [givenName = "", ...rest] = (start.name ?? "").split(" ");
    return {
      ...NO_FIELDS,
      givenName,
      familyName: rest.join(" "),
      emails: [{ label: "home", value: start.email ?? "" }],
    };
  });
  const [chosen, setBook] = useState<number | null>(null);
  const book = contact?.bookId ?? chosen ?? books[0]?.id;
  const [saving, setSaving] = useState(false);
  const set = (patch: Partial<Fields>) => setFields((f) => ({ ...f, ...patch }));
  const filled = (k: ListKey) => fields[k].filter((x) => x.value.trim() !== "");
  const badEmail = filled("emails").some((e) => !isEmail(e.value.trim()));
  const empty =
    !fields.givenName.trim() &&
    !fields.familyName.trim() &&
    !fields.organization.trim() &&
    filled("emails").length === 0;

  const save = async () => {
    if (empty || badEmail || saving || book === undefined) return;
    setSaving(true);
    try {
      const id = await api.contacts.save(contact?.id ?? null, book, {
        ...fields,
        emails: filled("emails").map((e) => ({ ...e, value: e.value.trim() })),
        phones: filled("phones"),
        addresses: filled("addresses"),
      });
      await client.invalidateQueries({ queryKey: ["contacts", "list"] });
      onDone(id);
    } catch (e) {
      toast.error("Contatto non salvato", {
        description: (e as CommandError | undefined)?.message,
      });
      invalidateContacts(client);
      setSaving(false);
    }
  };
  const text = (
    key: "givenName" | "familyName" | "nickname" | "organization" | "jobTitle",
    label: string,
    focus = false,
  ) => (
    <label className="flex flex-col gap-1 text-xs text-muted-foreground">
      {label}
      <Input
        autoFocus={focus}
        value={fields[key]}
        onChange={(e) => set({ [key]: e.target.value })}
        className="text-foreground"
      />
    </label>
  );

  return (
    <form
      className="flex h-full flex-col"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
          e.preventDefault();
          void save();
        } else if (e.key === "Escape" && !e.defaultPrevented) {
          e.preventDefault();
          onDone(null);
        }
      }}
    >
      <header data-tauri-drag-region className="flex items-center gap-2 border-b px-6 py-3">
        <h2 className="mr-auto font-display text-lg font-semibold">
          {contact ? "Modifica contatto" : "Nuovo contatto"}
        </h2>
        <Button type="button" variant="ghost" size="sm" onClick={() => onDone(null)}>
          Annulla
        </Button>
        <Button type="submit" size="sm" disabled={empty || badEmail || saving}>
          {saving && <Loader2 className="animate-spin" />} Salva
        </Button>
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
        <div className="mx-auto flex max-w-xl flex-col gap-5">
          <div className="grid grid-cols-2 gap-3">
            {text("givenName", "Nome", true)}
            {text("familyName", "Cognome")}
            {text("organization", "Azienda")}
            {text("jobTitle", "Ruolo")}
          </div>
          {LISTS.map(({ key, ...l }) => (
            <Several
              key={key}
              {...l}
              value={fields[key]}
              onChange={(v) => set({ [key]: v })}
              invalid={key === "emails" ? (v) => v.trim() !== "" && !isEmail(v.trim()) : undefined}
            />
          ))}
          <div className="grid grid-cols-2 gap-3">
            {text("nickname", "Soprannome")}
            <Birthday value={fields.birthday} onChange={(birthday) => set({ birthday })} />
          </div>
          <label className="flex flex-col gap-1 text-xs text-muted-foreground">
            Note
            <textarea
              rows={3}
              value={fields.notes}
              onChange={(e) => set({ notes: e.target.value })}
              className="resize-y rounded-md border border-input bg-transparent px-3 py-2 text-sm text-foreground shadow-xs outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 dark:bg-input/30"
            />
          </label>
          {!contact && books.length > 1 && (
            <label className="flex flex-col gap-1 text-xs text-muted-foreground">
              Salva in
              <Select value={String(book)} onValueChange={(v) => setBook(Number(v))}>
                <SelectTrigger className="w-full text-foreground">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {books.map((b) => (
                    <SelectItem key={b.id} value={String(b.id)}>
                      {accounts.find((a) => a.id === b.accountId)?.label} · {b.name}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </label>
          )}
        </div>
      </div>
    </form>
  );
}

function Several({
  title,
  labels,
  placeholder,
  value,
  onChange,
  invalid,
}: {
  title: string;
  labels: string[];
  placeholder: string;
  value: { label: string; value: string }[];
  onChange: (v: { label: string; value: string }[]) => void;
  invalid?: (v: string) => boolean;
}) {
  const change = (i: number, patch: Partial<{ label: string; value: string }>) =>
    onChange(value.map((x, j) => (j === i ? { ...x, ...patch } : x)));
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="mb-1 text-xs text-muted-foreground">{title}</legend>
      {value.map((x, i) => (
        <div key={i} className="flex items-center gap-2">
          <Select value={x.label || "other"} onValueChange={(label) => change(i, { label })}>
            <SelectTrigger className="w-32 shrink-0" aria-label={`Tipo di ${title.toLowerCase()}`}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {(labels.includes(x.label || "other") ? labels : [x.label, ...labels]).map((l) => (
                <SelectItem key={l} value={l}>
                  {labelText(l)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <Input
            aria-label={title}
            placeholder={placeholder}
            value={x.value}
            aria-invalid={invalid?.(x.value) || undefined}
            onChange={(e) => change(i, { value: e.target.value })}
          />
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label="Togli"
            className="text-muted-foreground"
            onClick={() => onChange(value.filter((_, j) => j !== i))}
          >
            <Minus />
          </Button>
        </div>
      ))}
      <button
        type="button"
        onClick={() => onChange([...value, { label: labels[0]!, value: "" }])}
        className={cn(
          "flex items-center gap-1.5 self-start text-xs text-muted-foreground hover:text-foreground",
        )}
      >
        <Plus className="size-3.5" /> Aggiungi
      </button>
    </fieldset>
  );
}

const MONTHS = Array.from({ length: 12 }, (_, i) =>
  new Intl.DateTimeFormat("it-IT", { month: "long" }).format(new Date(2000, i, 1)),
);

/** The year may be missing, so a date field will not do. */
function Birthday({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const m = /^(?:(\d{4})|-)-(\d\d)-(\d\d)$/.exec(value);
  const [draft, setDraft] = useState({
    day: m ? String(Number(m[3])) : "",
    month: m ? String(Number(m[2])) : "",
    year: m?.[1] ?? "",
  });
  const change = (patch: Partial<typeof draft>) => {
    const d = { ...draft, ...patch };
    setDraft(d);
    const day = Number(d.day);
    if (!day || !d.month) return onChange("");
    const pad = (n: string | number) => String(n).padStart(2, "0");
    const last = new Date(Number(d.year) || 2000, Number(d.month), 0).getDate();
    const year = /^\d{4}$/.test(d.year) ? d.year : "-";
    onChange(`${year}-${pad(d.month)}-${pad(Math.min(day, last))}`);
  };
  return (
    <div className="flex flex-col gap-1 text-xs text-muted-foreground">
      Compleanno
      <div className="flex gap-1.5 text-foreground">
        <Input
          aria-label="Giorno"
          inputMode="numeric"
          placeholder="gg"
          maxLength={2}
          value={draft.day}
          onChange={(e) => change({ day: e.target.value.replace(/\D/g, "") })}
          className="w-12 px-2 text-center"
        />
        <Select value={draft.month} onValueChange={(month) => change({ month })}>
          <SelectTrigger className="min-w-0 flex-1" aria-label="Mese">
            <SelectValue placeholder="mese" />
          </SelectTrigger>
          <SelectContent>
            {MONTHS.map((name, i) => (
              <SelectItem key={name} value={String(i + 1)}>
                {name}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Input
          aria-label="Anno"
          inputMode="numeric"
          placeholder="anno"
          maxLength={4}
          value={draft.year}
          onChange={(e) => change({ year: e.target.value.replace(/\D/g, "") })}
          className="w-16 px-2 text-center"
        />
      </div>
    </div>
  );
}
