/** "Archiviare 34 conversazioni?" (Settings → Generale). */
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
  const close = () => useMail.setState({ confirm: null });
  return (
    <AlertDialog open={asked !== null} onOpenChange={(open) => !open && close()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{asked?.question}</AlertDialogTitle>
          <AlertDialogDescription>Subito dopo puoi ancora annullare.</AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Annulla</AlertDialogCancel>
          <AlertDialogAction onClick={() => asked?.run()}>{asked?.verb}</AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
