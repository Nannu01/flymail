import type { QueryClient } from "@tanstack/react-query";
import { toast } from "sonner";

import { api } from "@/lib/tauri";

import { deviceErrorText } from "./data";

/** The account that holds the shared data may be here now: joins the other devices. */
export async function finishPairing(client: QueryClient): Promise<void> {
  try {
    if (!(await api.devices.finishPairing())) return;
    toast.success("Telefono collegato", {
      description: "Preferenze, firme, modelli e il resto arrivano tra poco.",
    });
    void client.invalidateQueries({ queryKey: ["devices"] });
  } catch (e) {
    toast.error(deviceErrorText(e));
  }
}
