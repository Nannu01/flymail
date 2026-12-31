import { ListChecks, ShieldCheck, Zap, type LucideIcon } from "lucide-react";

import type { Autonomy } from "@/lib/bindings";

/** What a command may do without asking, from the most careful. */
export const AUTONOMY: { id: Autonomy; label: string; hint: string; icon: LucideIcon }[] = [
  {
    id: "review",
    label: "Mostrami prima",
    hint: "Prepara tutto in un riepilogo: parte con un tuo clic.",
    icon: ListChecks,
  },
  {
    id: "careful",
    label: "Chiedi per le cose delicate",
    hint: "Fa subito ciò che si annulla; per invii, inviti ed eliminazioni chiede.",
    icon: ShieldCheck,
  },
  {
    id: "free",
    label: "Fai tutto subito",
    hint: "Nessuna domanda, tranne prima di eliminare per sempre.",
    icon: Zap,
  },
];
