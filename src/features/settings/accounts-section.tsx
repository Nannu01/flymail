/** Settings → Account (docs/UI_SPEC.md §12): name, color, reconnect, remove; Google client. */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { KeyRound, Plus, RefreshCw, Server, Trash2 } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { AccountBubble } from "@/components/mail/account-mark";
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
import { Input } from "@/components/ui/input";
import { ColorPicker } from "@/features/accounts/color-picker";
import { mailKeys, refreshAccounts, useAccounts } from "@/features/mail/data";
import { useMail } from "@/features/mail/store";
import type { Account } from "@/features/mail/types";
import type { AccountColor } from "@/lib/colors";
import { api } from "@/lib/tauri";

import { ConnectionDialog } from "./connection-dialog";

const STATUS: Record<Account["status"], { text: string; tone: string }> = {
  ok: { text: "Sincronizzato", tone: "bg-success" },
  syncing: { text: "Sincronizzazione…", tone: "bg-primary" },
  offline: { text: "Non raggiungibile", tone: "bg-warning" },
  error: { text: "Errore di sincronizzazione", tone: "bg-warning" },
  auth_required: { text: "Da ricollegare", tone: "bg-destructive" },
};

export function AccountsSection() {
  const { accounts } = useAccounts();
  const openWizard = useMail((s) => s.openWizard);
  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-col gap-3">
        {accounts.length === 0 && (
          <p className="text-sm text-muted-foreground">Nessun account collegato.</p>
        )}
        {accounts.map((a) => (
          <AccountCard key={a.id} account={a} />
        ))}
        <Button variant="outline" className="self-start" onClick={() => openWizard()}>
          <Plus /> Aggiungi account
        </Button>
      </div>
      <GoogleClient />
    </div>
  );
}

function AccountCard({ account }: { account: Account }) {
  const client = useQueryClient();
  const openWizard = useMail((s) => s.openWizard);
  const [label, setLabel] = useState(account.label);
  const [confirm, setConfirm] = useState(false);
  const [connection, setConnection] = useState(false);
  const status = STATUS[account.status] ?? STATUS.error;

  const save = async (next: { label?: string; color?: AccountColor }) => {
    const l = (next.label ?? label).trim();
    if (!l) {
      setLabel(account.label);
      return;
    }
    try {
      await api.accounts.update(account.id, l, next.color ?? account.color);
      refreshAccounts(client);
    } catch {
      toast.error("Modifica non salvata");
    }
  };
  const remove = async () => {
    try {
      await api.accounts.remove(account.id);
      refreshAccounts(client);
      toast.success(`${account.label} rimosso da Flymail`, {
        description: "La posta resta sul server: puoi ricollegarlo quando vuoi.",
      });
    } catch {
      toast.error("Non è stato possibile rimuovere l'account");
    }
  };

  return (
    <div className="flex flex-col gap-3 rounded-[12px] border p-4">
      <div className="flex items-center gap-3">
        <AccountBubble account={account} size={34} />
        <div className="min-w-0 flex-1">
          <Input
            aria-label="Nome dell'account"
            value={label}
            maxLength={40}
            onChange={(e) => setLabel(e.target.value)}
            onBlur={() => label.trim() !== account.label && void save({ label })}
            onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
            className="h-8 max-w-64 font-medium"
          />
          <div className="mt-1 flex items-center gap-2 text-xs text-muted-foreground">
            <span>{account.email}</span>·
            <span className={`size-1.5 rounded-full ${status.tone}`} />
            <span title={account.statusDetail ?? undefined}>{status.text}</span>
            {account.legacy && (
              <span
                className="rounded-full px-1.5 text-[10px] leading-4 font-semibold"
                style={{
                  color: "var(--warning)",
                  background: "color-mix(in oklch, var(--warning) 16%, transparent)",
                }}
              >
                Legacy
              </span>
            )}
          </div>
        </div>
        <div className="flex gap-1">
          {account.status === "auth_required" ? (
            <Button size="sm" onClick={() => openWizard(account.id)}>
              <KeyRound /> Ricollega
            </Button>
          ) : (
            <Button
              size="sm"
              variant="ghost"
              aria-label="Sincronizza ora"
              onClick={() => void api.mail.syncNow(account.id)}
            >
              <RefreshCw />
            </Button>
          )}
          {account.provider !== "gmail" && (
            <Button
              size="sm"
              variant="ghost"
              aria-label="Connessione"
              title="Connessione"
              onClick={() => setConnection(true)}
            >
              <Server />
            </Button>
          )}
          <Button
            size="sm"
            variant="ghost"
            aria-label="Rimuovi account"
            className="text-muted-foreground hover:text-destructive"
            onClick={() => setConfirm(true)}
          >
            <Trash2 />
          </Button>
        </div>
      </div>
      <ColorPicker value={account.color} onChange={(color) => void save({ color })} />

      {connection && <ConnectionDialog account={account} onClose={() => setConnection(false)} />}
      <AlertDialog open={confirm} onOpenChange={setConfirm}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Rimuovere {account.label}?</AlertDialogTitle>
            <AlertDialogDescription>
              Flymail cancella la copia locale della posta e le credenziali dal Portachiavi. Sul
              server di {account.email} non cambia nulla.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Annulla</AlertDialogCancel>
            <AlertDialogAction variant="destructive" onClick={() => void remove()}>
              Rimuovi
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

function GoogleClient() {
  const info = useQuery({ queryKey: mailKeys.googleClient, queryFn: api.accounts.googleClient });
  const openWizard = useMail((s) => s.openWizard);
  if (!info.data?.saved) return null;
  return (
    <div className="flex items-center justify-between gap-4 border-t pt-5">
      <div className="min-w-0">
        <p className="text-sm font-medium">Client OAuth di Google</p>
        <p className="truncate font-mono text-xs text-muted-foreground">{info.data.clientId}</p>
      </div>
      <Button variant="outline" size="sm" onClick={() => openWizard()}>
        Sostituisci
      </Button>
    </div>
  );
}
