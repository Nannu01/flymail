/** The AI of the app: Claude Code on a computer, Gemini Nano on a phone. */
import { useQuery, useQueryClient } from "@tanstack/react-query";

import type { AiEngine, AiStatus_Serialize as AiStatus, CommandError } from "@/lib/bindings";
import { isPhone } from "@/lib/platform";
import { useSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";

const STATUS = ["ai", "status"] as const;

export const summaryKey = (message: number) => ["ai", "summary", message] as const;
export const translationKey = (message: number) => ["ai", "translation", message] as const;
export const repliesKey = (message: number) => ["ai", "replies", message] as const;
export const eventsKey = (message: number) => ["ai", "events", message] as const;
/** How many conversations hold each kind of thing. */
export const kindsKey = ["ai", "kinds"] as const;
export const briefKey = ["ai", "brief"] as const;

/** An answer that does not change: once is enough until the app closes. */
export const ONCE = {
  staleTime: Infinity,
  gcTime: Infinity,
  retry: false,
  refetchOnWindowFocus: false,
  refetchOnReconnect: false,
} as const;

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
  switch ((e as Partial<CommandError> | null)?.kind) {
    case "aiNoComputer":
      return "Il computer non ha risposto. Controlla che sia acceso, connesso e con Flymail aperta, poi riprova.";
    case "aiSignIn":
      if (isPhone)
        return "Claude Code sul computer non è collegato al tuo account. Aprilo lì nel terminale, accedi e riprova.";
      return "Claude Code non è collegato al tuo account. Aprilo nel terminale, accedi e riprova.";
    case "aiOutdated":
      return "Claude Code è una versione troppo vecchia. Aggiornalo dal terminale con «claude update» e riprova.";
    case "aiBusy":
      return engine === "claude"
        ? "Hai raggiunto i limiti del tuo piano, o c'è troppo traffico. Riprova più tardi."
        : "L'AI del telefono è occupata o ha lavorato troppo. Riprova tra qualche minuto.";
    case "clientMissing":
      return isPhone
        ? "Sul computer non c'è Claude Code: installalo lì e riprova."
        : "Claude Code non è più su questo computer.";
    case "network":
    case "accountUnavailable":
      return "Il messaggio non è ancora stato scaricato e l'account non risponde.";
    default:
      return "L'AI non ha risposto. Controlla la connessione e riprova.";
  }
}

/** What went wrong in the words of who refused, when it says more than [aiError]. */
export function aiDetail(e: unknown): string | null {
  // Not from our commands: the app itself refused, and says why in a sentence.
  if (typeof e === "string") return e.trim() || null;
  if (e instanceof Error) return e.message || null;
  const { kind, message } = e as CommandError;
  return kind === "aiFailed" && message?.trim() ? message.trim() : null;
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
