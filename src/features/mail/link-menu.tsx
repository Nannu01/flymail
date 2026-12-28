/** A link of a message held under the finger, on a phone: where it goes and what to do with it. */
import { Copy, ExternalLink, Share2, TriangleAlert } from "lucide-react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { api } from "@/lib/tauri";

import { linkTitle } from "./link-title";

export type HeldLink = { text: string; href: string };

function addressIn(mailto: string): string {
  const address = mailto.slice("mailto:".length).split("?")[0] ?? "";
  try {
    return decodeURIComponent(address);
  } catch {
    return address;
  }
}

export function LinkMenu({
  link,
  onOpen,
  onClose,
}: {
  link: HeldLink | null;
  onOpen: (href: string) => void;
  onClose: () => void;
}) {
  if (!link) return null;
  const mail = /^mailto:/i.test(link.href);
  // Of an address of mail people want the address.
  const plain = mail ? addressIn(link.href) : link.href;
  const [warning] = linkTitle(link.text, link.href).split("\n", 1);
  const choose = (run: () => void) => () => {
    onClose();
    run();
  };
  const copy = () =>
    void navigator.clipboard
      .writeText(plain)
      .then(() => toast.success(mail ? "Indirizzo copiato" : "Link copiato", { duration: 1500 }))
      .catch(() => toast.error("Non è stato possibile copiarlo"));
  const share = () =>
    void api.phone.shareText(plain).catch(() => toast.error("Non è stato possibile condividerlo"));
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="gap-4">
        <DialogHeader className="min-w-0 text-left">
          <DialogTitle className="line-clamp-2 pr-6">
            {link.text.trim() || (mail ? "Indirizzo" : "Link")}
          </DialogTitle>
          <DialogDescription className="max-h-32 overflow-y-auto break-all select-text">
            {plain}
          </DialogDescription>
          {warning?.startsWith("Attenzione") && (
            <p className="flex items-start gap-2 text-sm text-destructive">
              <TriangleAlert className="mt-0.5 size-4 shrink-0" /> {warning}
            </p>
          )}
        </DialogHeader>
        <div className="grid grid-cols-3 gap-2">
          <Button onClick={choose(() => onOpen(link.href))}>
            <ExternalLink /> {mail ? "Scrivi" : "Apri"}
          </Button>
          <Button variant="outline" onClick={choose(copy)}>
            <Copy /> Copia
          </Button>
          <Button variant="outline" onClick={choose(share)}>
            <Share2 /> Condividi
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
