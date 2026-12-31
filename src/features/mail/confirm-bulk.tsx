/** "Archiviare 34 conversazioni?" (Settings → Generale), and the other questions about mail. */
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

import { useMail } from "./store";

export function ConfirmBulk() {
  const asked = useMail((s) => s.confirm);
  // What it says must not change while it fades away.
  const [shown, setShown] = useState(asked);
  if (asked && asked !== shown) setShown(asked);
  const close = () => useMail.setState({ confirm: null });
  return (
    <AlertDialog open={asked !== null} onOpenChange={(open) => !open && close()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{shown?.question}</AlertDialogTitle>
          <AlertDialogDescription>
            {shown?.text ?? "Subito dopo puoi ancora annullare."}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Annulla</AlertDialogCancel>
          <AlertDialogAction onClick={() => asked?.run()}>{shown?.verb}</AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
