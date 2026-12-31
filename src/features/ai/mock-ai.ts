/** The preview in a browser has no model: it answers with what one would write. */
import type { AiDraft_Serialize, AiStatus_Serialize, AiTask } from "@/lib/bindings";
import { isPhone } from "@/lib/platform";

const later = <T>(value: T, ms = 1200) => new Promise<T>((r) => setTimeout(() => r(value), ms));

export const mockAi = {
  status: (): AiStatus_Serialize => ({
    engine: isPhone ? "nano" : "claude",
    state: "ready",
    megabytes: null,
  }),
  summarize: () =>
    later(
      "Il gruppo ha quasi finito il progetto e chiede una revisione prima della consegna.\n- Rileggere il capitolo 3 entro giovedì 7 gennaio\n- Incontro venerdì alle 15:00 in aula studio",
    ),
  write: (task: AiTask, wish: string, text: string): Promise<AiDraft_Serialize> =>
    later(
      task === "write"
        ? {
            subject: "Una richiesta",
            text: `Buongiorno,\n\nle scrivo per questo: ${wish}.\n\nGrazie e buona giornata`,
          }
        : { subject: null, text: `${text.trim()}\n\n(${task})` },
    ),
};
