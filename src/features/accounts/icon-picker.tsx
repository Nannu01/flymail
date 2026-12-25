/** What stands for an account: its picture, an icon or the initial (docs/UI_SPEC.md §12). */
import { useQueryClient } from "@tanstack/react-query";
import { ImageUp, Loader2 } from "lucide-react";
import { useRef, useState } from "react";
import { toast } from "sonner";

import { ACCOUNT_ICONS } from "@/components/mail/account-icons";
import { AccountBubble } from "@/components/mail/account-mark";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { refreshAccounts } from "@/features/mail/data";
import type { Account } from "@/features/mail/types";
import { readBase64 } from "@/lib/files";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { commandErrorText } from "./servers";

const MAX_BYTES = 10 * 1024 * 1024;

export function AccountIconPicker({
  account,
  onPick,
}: {
  account: Account;
  onPick: (icon: string) => void;
}) {
  const client = useQueryClient();
  const file = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);

  const upload = async (picked: File | undefined) => {
    if (!picked) return;
    if (picked.size > MAX_BYTES) {
      toast.error("L'immagine è troppo grande", { description: "Il limite è 10 MB." });
      return;
    }
    setBusy(true);
    try {
      await api.accounts.setPhoto(account.id, await readBase64(picked));
      refreshAccounts(client);
    } catch (e) {
      toast.error("Immagine non usata", { description: commandErrorText(e) });
    } finally {
      setBusy(false);
    }
  };

  const choice = (icon: string, name: string, shown: Account, extra?: string) => (
    <button
      key={icon}
      type="button"
      title={name}
      aria-label={name}
      aria-pressed={account.icon === icon}
      onClick={() => onPick(icon)}
      className={cn(
        "flex items-center gap-2 rounded-lg p-1.5 text-left text-sm hover:bg-hover",
        account.icon === icon && "bg-selection",
      )}
    >
      <AccountBubble account={shown} size={28} />
      {extra}
    </button>
  );

  return (
    <Popover>
      <PopoverTrigger asChild>
        <button
          type="button"
          aria-label={`Icona di ${account.label}`}
          title="Cambia icona"
          className="rounded-full transition hover:opacity-80 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
        >
          <AccountBubble account={account} size={38} />
        </button>
      </PopoverTrigger>
      <PopoverContent align="start" className="flex w-72 flex-col gap-2">
        <div className="flex flex-col">
          {account.providerPhoto &&
            choice(
              "auto",
              "Foto del profilo",
              { ...account, icon: "auto" },
              account.provider === "gmail" ? "Foto del profilo Google" : "Foto del profilo",
            )}
          {account.photo &&
            choice("photo", "La tua immagine", { ...account, icon: "photo" }, "La tua immagine")}
          {choice("letter", "Iniziale", { ...account, icon: "letter" }, "Iniziale")}
          <button
            type="button"
            disabled={busy}
            onClick={() => file.current?.click()}
            className="flex items-center gap-2 rounded-lg p-1.5 text-left text-sm hover:bg-hover"
          >
            <span className="flex size-7 items-center justify-center rounded-full border border-dashed text-muted-foreground">
              {busy ? <Loader2 className="size-4 animate-spin" /> : <ImageUp className="size-4" />}
            </span>
            {account.photo ? "Scegli un'altra immagine…" : "Scegli un'immagine…"}
          </button>
          <input
            ref={file}
            type="file"
            accept="image/png,image/jpeg,image/webp,image/gif"
            className="hidden"
            onChange={(e) => {
              void upload(e.target.files?.[0]);
              e.target.value = "";
            }}
          />
        </div>
        <div className="grid grid-cols-7 border-t pt-2">
          {ACCOUNT_ICONS.map((i) =>
            choice(`icon:${i.id}`, i.name, { ...account, icon: `icon:${i.id}` }),
          )}
        </div>
      </PopoverContent>
    </Popover>
  );
}
