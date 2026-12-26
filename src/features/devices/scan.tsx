/** On a phone: reads the QR code a computer shows, then asks only for the sign-in. */
import { useQueryClient } from "@tanstack/react-query";
import { Loader2, ScanQrCode } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { mailKeys } from "@/features/mail/data";
import { useMail } from "@/features/mail/store";
import { api } from "@/lib/tauri";

import { deviceErrorText } from "./data";
import { finishPairing } from "./pairing";

export function ScanButton({ size = "sm" }: { size?: "sm" | "default" }) {
  const client = useQueryClient();
  const openWizard = useMail((s) => s.openWizard);
  const [busy, setBusy] = useState(false);
  const scan = async () => {
    setBusy(true);
    try {
      const read = await api.devices.scan();
      if (!read) return;
      await client.invalidateQueries({ queryKey: mailKeys.googleClient });
      void client.invalidateQueries({ queryKey: ["update-info"] });
      if (read.here) await finishPairing(client);
      else openWizard(undefined, read.account);
    } catch (e) {
      toast.error(deviceErrorText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Button size={size} disabled={busy} onClick={() => void scan()}>
      {busy ? <Loader2 className="animate-spin" /> : <ScanQrCode />} Inquadra il codice
    </Button>
  );
}
