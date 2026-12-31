/** Summaries and help with writing: Claude Code on a computer, Gemini Nano on a phone. */
import { useQuery, useQueryClient } from "@tanstack/react-query";

import type { AiEngine, AiStatus_Serialize as AiStatus, CommandError } from "@/lib/bindings";
import { useSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";

const STATUS = ["ai", "status"] as const;

export const AI_NAME: Record<AiEngine, string> = { claude: "Claude", nano: "Gemini Nano" };

export const summaryKey = (message: number) => ["ai", "summary", message] as const;

export type Ai = {
  status: AiStatus | undefined;
  /** The buttons are there. A phone without a model has nothing to offer. */
  shown: boolean;
  /** Can answer now. */
  ready: boolean;
  prepare: () => Promise<void>;
};

export function useAi(): Ai {
  const client = useQueryClient();
  const { ai } = useSettings();
  const { data: status } = useQuery({
    queryKey: STATUS,
    queryFn: api.ai.status,
    staleTime: 60_000,
    retry: false,
    refetchInterval: (q) => (q.state.data?.state === "downloading" ? 1500 : false),
  });
  const again = () => client.invalidateQueries({ queryKey: STATUS });
  return {
    status,
    shown:
      ai.buttons &&
      status !== undefined &&
      !(status.engine === "nano" && status.state === "missing"),
    ready: status?.state === "ready" && (status.engine === "nano" || ai.claude),
    prepare: async () => {
      await api.ai.prepare();
      await again();
    },
  };
}

export function aiError(e: unknown, engine: AiEngine): string {
  switch ((e as CommandError).kind) {
    case "aiSignIn":
      return "Claude Code non è collegato al tuo account. Aprilo nel terminale, accedi e riprova.";
    case "aiBusy":
      return engine === "claude"
        ? "Hai raggiunto i limiti del tuo piano Claude, o Claude è molto richiesto. Riprova più tardi."
        : "Gemini Nano è occupato o ha lavorato troppo. Riprova tra qualche minuto.";
    case "clientMissing":
      return "Claude Code non è più su questo computer.";
    case "network":
    case "accountUnavailable":
      return "Il messaggio non è ancora stato scaricato e l'account non risponde.";
    default:
      return engine === "claude"
        ? "Claude non ha risposto. Controlla la connessione e riprova."
        : "Gemini Nano non ha risposto. Riprova tra poco.";
  }
}

/** The lines of a summary: sentences, and the points that start with a dash. */
export function linesOf(text: string): { point: boolean; text: string }[] {
  return text
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean)
    .map((l) => {
      const point = /^[-•*]\s+/.exec(l);
      return point ? { point: true, text: l.slice(point[0].length) } : { point: false, text: l };
    });
}

const escape = (s: string) =>
  s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

/** Plain text as the editor writes it: a paragraph for each line. */
export const asParagraphs = (text: string) =>
  text
    .trim()
    .split("\n")
    .map((l) => `<p>${escape(l.trim())}</p>`)
    .join("");
