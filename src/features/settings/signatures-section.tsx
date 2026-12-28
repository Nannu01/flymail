/** Settings → Firme (docs/UI_SPEC.md §9.1). */
import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { composeKeys, useSignatures } from "@/features/compose/data";
import { mailKeys, useMailAccounts } from "@/features/mail/data";
import type { Account } from "@/features/mail/types";
import type { Signature } from "@/lib/bindings";
import { accountColorCss } from "@/lib/colors";
import { api } from "@/lib/tauri";

import { ConfirmDelete, Library, TextBox } from "./library";

const EMPTY: Signature = { id: 0, name: "", bodyHtml: "<p></p>", aboveQuote: false };

export function SignaturesSection() {
  const signatures = useSignatures();
  const { accounts } = useMailAccounts();
  const [picked, setPicked] = useState<number | null>(null);
  const [adding, setAdding] = useState(false);
  const current = adding ? EMPTY : (signatures.find((s) => s.id === picked) ?? signatures[0]);

  return (
    <div className="flex flex-col gap-8">
      <div>
        <Library
          items={signatures}
          selected={adding ? 0 : (current?.id ?? null)}
          onSelect={(id) => {
            setAdding(false);
            setPicked(id);
          }}
          addLabel="Nuova firma"
          onAdd={() => setAdding(true)}
        />
        {current ? (
          <SignatureEditor
            key={current.id}
            signature={current}
            onSaved={(id) => {
              setAdding(false);
              setPicked(id);
            }}
          />
        ) : (
          <p className="text-sm text-muted-foreground">
            Non ci sono firme. Creane una e sceglila qui sotto per i tuoi account.
          </p>
        )}
      </div>
      {accounts.length > 0 && signatures.length > 0 && (
        <div>
          <h3 className="mb-1 text-sm font-semibold">Firma di ogni account</h3>
          <p className="mb-3 text-xs text-muted-foreground">
            Mentre scrivi, cambiando “Da” la firma cambia da sola, se non l'hai modificata.
          </p>
          <div className="grid grid-cols-[1fr_11rem_11rem] items-center gap-x-3 gap-y-2 text-sm phone:grid-cols-2">
            <span className="phone:hidden" />
            <span className="text-xs text-muted-foreground">Nuovi messaggi</span>
            <span className="text-xs text-muted-foreground">Risposte e inoltri</span>
            {accounts.map((a) => (
              <AccountSignatures key={a.id} account={a} signatures={signatures} />
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

function AccountSignatures({ account, signatures }: { account: Account; signatures: Signature[] }) {
  const client = useQueryClient();
  const set = async (forNew: number | null, forReply: number | null) => {
    try {
      await api.compose.setAccountSignatures(account.id, forNew, forReply);
    } catch {
      toast.error("Non è stato possibile cambiare la firma");
    }
    await client.invalidateQueries({ queryKey: mailKeys.accounts });
  };
  const select = (label: string, value: number | null, onChange: (v: number | null) => void) => (
    <Select
      value={String(value ?? "none")}
      onValueChange={(v) => onChange(v === "none" ? null : Number(v))}
    >
      <SelectTrigger size="sm" className="w-full" aria-label={`${label}, ${account.label}`}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        <SelectItem value="none">Nessuna</SelectItem>
        {signatures.map((s) => (
          <SelectItem key={s.id} value={String(s.id)}>
            {s.name}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
  return (
    <>
      <span className="flex min-w-0 items-center gap-2 phone:col-span-2 phone:mt-2">
        <span
          className="size-2.5 shrink-0 rounded-full"
          style={{ background: accountColorCss(account.color) }}
        />
        <span className="truncate">{account.label}</span>
      </span>
      {select(
        "Firma per i nuovi messaggi",
        account.signatureNew,
        (v) => void set(v, account.signatureReply),
      )}
      {select(
        "Firma per le risposte",
        account.signatureReply,
        (v) => void set(account.signatureNew, v),
      )}
    </>
  );
}

function SignatureEditor({
  signature,
  onSaved,
}: {
  signature: Signature;
  onSaved: (id: number | null) => void;
}) {
  const client = useQueryClient();
  const [value, setValue] = useState(signature);
  const [confirming, setConfirming] = useState(false);
  const changed = JSON.stringify(value) !== JSON.stringify(signature);
  const reload = () => client.invalidateQueries({ queryKey: composeKeys.signatures });

  const save = async () => {
    try {
      const id = await api.compose.saveSignature(value);
      await reload();
      onSaved(id);
      toast.success("Firma salvata", { duration: 1500 });
    } catch {
      toast.error("Non è stato possibile salvare la firma");
    }
  };
  const remove = async () => {
    try {
      await api.compose.deleteSignature(signature.id);
      await reload();
      await client.invalidateQueries({ queryKey: mailKeys.accounts });
      onSaved(null);
    } catch {
      toast.error("Non è stato possibile eliminare la firma");
    }
  };

  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-center gap-3">
        <Label htmlFor="signature-name" className="shrink-0">
          Nome
        </Label>
        <Input
          id="signature-name"
          value={value.name}
          autoFocus={signature.id === 0}
          placeholder="Per esempio: Lavoro"
          onChange={(e) => setValue({ ...value, name: e.target.value })}
        />
      </div>
      <TextBox
        label="Testo della firma"
        placeholder="Il tuo nome, il ruolo, un logo…"
        html={signature.bodyHtml}
        onChange={(bodyHtml) => setValue((v) => ({ ...v, bodyHtml }))}
      />
      <div className="flex items-center justify-between gap-4 phone:flex-col phone:items-start phone:gap-2">
        <span className="text-sm">Nelle risposte</span>
        <ToggleGroup
          type="single"
          variant="outline"
          size="sm"
          value={value.aboveQuote ? "above" : "below"}
          onValueChange={(v) => v && setValue({ ...value, aboveQuote: v === "above" })}
        >
          <ToggleGroupItem value="above" className="px-3">
            Sopra il testo citato
          </ToggleGroupItem>
          <ToggleGroupItem value="below" className="px-3">
            Sotto il testo citato
          </ToggleGroupItem>
        </ToggleGroup>
      </div>
      <div className="flex items-center gap-2">
        <Button size="sm" disabled={!changed || !value.name.trim()} onClick={() => void save()}>
          Salva
        </Button>
        {signature.id === 0 ? (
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
        name={signature.name}
        open={confirming}
        onClose={() => setConfirming(false)}
        onConfirm={() => void remove()}
      />
    </div>
  );
}
