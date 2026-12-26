/** Settings → Account (docs/UI_SPEC.md §12): name, color, reconnect, remove; Google client. */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { GripVertical, KeyRound, Plus, RefreshCw, Server, Trash2 } from "lucide-react";
import { Reorder, useDragControls } from "motion/react";
import { useState } from "react";
import { toast } from "sonner";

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
import { AccountIconPicker } from "@/features/accounts/icon-picker";
import { mailKeys, refreshAccounts, useAccounts } from "@/features/mail/data";
import { useMail } from "@/features/mail/store";
import type { Account } from "@/features/mail/types";
import { ServicePicker, type Service } from "@/features/accounts/services";
import { isPhone } from "@/lib/platform";
import type { CommandError, Services } from "@/lib/bindings";
import type { AccountColor } from "@/lib/colors";
import { api } from "@/lib/tauri";

import { ConnectionDialog, type ConnectionTab } from "./connection-dialog";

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
        <AccountOrder accounts={accounts} />
        <Button variant="outline" className="self-start" onClick={() => openWizard()}>
          <Plus /> Aggiungi account
        </Button>
      </div>
      <GoogleClient />
    </div>
  );
}

/** The cards can be dragged by their handle, or moved with the arrows of the keyboard. */
function AccountOrder({ accounts }: { accounts: Account[] }) {
  const client = useQueryClient();
  // The order while dragging; the saved one the rest of the time.
  const [dragged, setDragged] = useState<number[] | null>(null);
  const ids = dragged ?? accounts.map((a) => a.id);
  const save = async (order: number[]) => {
    setDragged(order);
    try {
      await api.accounts.order(order);
      await refreshAccounts(client);
    } catch {
      toast.error("Ordine non salvato");
    }
    setDragged(null);
  };
  const move = (id: number, by: -1 | 1) => {
    const from = ids.indexOf(id);
    const to = from + by;
    if (to < 0 || to >= ids.length) return;
    const next = ids.filter((i) => i !== id);
    next.splice(to, 0, id);
    void save(next);
  };
  return (
    <Reorder.Group
      as="div"
      axis="y"
      values={ids}
      onReorder={setDragged}
      className="flex flex-col gap-3"
    >
      {ids.map((id) => {
        const account = accounts.find((a) => a.id === id);
        return (
          account && (
            <SortableCard
              key={id}
              account={account}
              sortable={accounts.length > 1}
              onDrop={() => dragged && void save(dragged)}
              onMove={(by) => move(id, by)}
            />
          )
        );
      })}
    </Reorder.Group>
  );
}

function SortableCard({
  account,
  sortable,
  onDrop,
  onMove,
}: {
  account: Account;
  sortable: boolean;
  onDrop: () => void;
  onMove: (by: -1 | 1) => void;
}) {
  const controls = useDragControls();
  return (
    <Reorder.Item
      as="div"
      value={account.id}
      dragListener={false}
      dragControls={controls}
      onDragEnd={onDrop}
      className="relative rounded-[12px] bg-island"
    >
      <AccountCard
        account={account}
        handle={
          sortable && (
            <button
              type="button"
              aria-label={`Sposta ${account.label}`}
              title="Trascina per riordinare, oppure usa le frecce ↑ ↓"
              onPointerDown={(e) => {
                e.preventDefault();
                e.currentTarget.focus();
                controls.start(e);
              }}
              onKeyDown={(e) => {
                if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
                e.preventDefault();
                onMove(e.key === "ArrowUp" ? -1 : 1);
              }}
              className="-ml-2 flex h-9 w-5 shrink-0 cursor-grab touch-none items-center justify-center rounded text-muted-foreground/60 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none active:cursor-grabbing"
            >
              <GripVertical className="size-4" />
            </button>
          )
        }
      />
    </Reorder.Item>
  );
}

function AccountCard({ account, handle }: { account: Account; handle: React.ReactNode }) {
  const client = useQueryClient();
  const openWizard = useMail((s) => s.openWizard);
  const [label, setLabel] = useState(account.label);
  const [confirm, setConfirm] = useState(false);
  const [connection, setConnection] = useState<ConnectionTab | null>(null);
  const status = STATUS[account.status] ?? STATUS.error;

  const save = async (next: { label?: string; color?: AccountColor; icon?: string }) => {
    const l = (next.label ?? label).trim();
    if (!l) {
      setLabel(account.label);
      return;
    }
    try {
      await api.accounts.update(
        account.id,
        l,
        next.color ?? account.color,
        next.icon ?? account.icon,
      );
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
    <div className="flex flex-col gap-3 rounded-[12px] border p-4 phone:p-3">
      <div className="flex items-center gap-3 phone:flex-wrap">
        {handle}
        <AccountIconPicker account={account} onPick={(icon) => void save({ icon })} />
        <div className="min-w-0 flex-1 phone:basis-[60%]">
          <Input
            aria-label="Nome dell'account"
            value={label}
            maxLength={40}
            onChange={(e) => setLabel(e.target.value)}
            onBlur={() => label.trim() !== account.label && void save({ label })}
            onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
            className="h-8 max-w-64 font-medium"
          />
          <div className="mt-1 flex items-center gap-2 text-xs text-muted-foreground phone:flex-wrap phone:gap-y-0 [&>span]:shrink-0">
            <span className="phone:w-full phone:truncate">{account.email}</span>
            <span className="phone:hidden">·</span>
            <span className={`size-1.5 rounded-full ${status.tone}`} />
            <span title={account.statusDetail ?? undefined}>{status.text}</span>
            {account.legacy && (
              <span
                className="rounded-full px-1.5 text-[10px] leading-4 font-semibold"
                style={{
                  color: "var(--warning-text)",
                  background: "color-mix(in oklch, var(--warning) 16%, transparent)",
                }}
              >
                Legacy
              </span>
            )}
          </div>
        </div>
        <div className="flex gap-1 phone:-my-1 phone:ml-auto">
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
              onClick={() => setConnection("servers")}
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
      <AccountServices account={account} onServers={() => setConnection("dav")} />

      {connection && (
        <ConnectionDialog account={account} tab={connection} onClose={() => setConnection(null)} />
      )}
      <AlertDialog open={confirm} onOpenChange={setConfirm}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Rimuovere {account.label}?</AlertDialogTitle>
            <AlertDialogDescription>
              Flymail cancella la copia locale della posta e le credenziali{" "}
              {isPhone ? "dal telefono" : "dal Portachiavi"}. Sul server di {account.email} non
              cambia nulla.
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

function AccountServices({ account, onServers }: { account: Account; onServers: () => void }) {
  const client = useQueryClient();
  const [busy, setBusy] = useState(false);
  // The addresses of these are the user's to give: Google's and Apple's are known.
  const own = account.provider === "imap";
  const dav = useQuery({
    queryKey: mailKeys.dav(account.id),
    queryFn: () => api.calendar.servers(account.id),
    enabled: own,
  }).data;
  const missing: Service[] = own
    ? [
        ...(dav?.calendars ? [] : (["calendar"] as const)),
        ...(dav?.contacts ? [] : (["contacts"] as const)),
      ]
    : [];
  const change = async (services: Services, service: Service) => {
    if (missing.includes(service)) return onServers();
    setBusy(true);
    try {
      await api.accounts.setServices(account.id, services);
      const mail = useMail.getState();
      // Its folders are no longer there.
      if (!services.mail && mail.folderId.startsWith(`${account.id}:`))
        useMail.setState({ folderId: "all:inbox", selectedId: null });
      await refreshAccounts(client);
      for (const key of ["calendar", "contacts", "pim", "compose"])
        void client.invalidateQueries({ queryKey: [key] });
    } catch (e) {
      toast.error("Modifica non salvata", {
        description: (e as CommandError | undefined)?.message,
      });
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="flex items-center gap-3">
      <span className="text-xs text-muted-foreground phone:hidden">Usa per</span>
      <ServicePicker
        value={account.services}
        missing={missing}
        disabled={busy}
        onChange={(s, which) => void change(s, which)}
      />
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
