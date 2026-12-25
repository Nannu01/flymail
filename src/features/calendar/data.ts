/** Calendars and events from the backend, and what can be done to them. */
import {
  keepPreviousData,
  useQueries,
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { useCallback, useMemo } from "react";
import { toast } from "sonner";

import { useAccounts } from "@/features/mail/data";
import type { Account } from "@/features/mail/types";
import type {
  Answer,
  Calendar_Serialize,
  CommandError,
  EventFields_Serialize,
  Occurrence_Serialize,
  PimProblem,
  Scope,
} from "@/lib/bindings";
import { accountColorCss } from "@/lib/colors";
import { useSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";

import { CHUNK_DAYS } from "./agenda";
import { useCalendar } from "./store";
import { addDays, DAY } from "./time";

export type Calendar = Omit<Calendar_Serialize, "color"> & {
  /** As the user chose it, or the server. */
  ownColor: string | null;
  /** CSS color to show. */
  color: string;
  account: Account | undefined;
};
export type Occurrence = Occurrence_Serialize;

export const calendarKeys = {
  all: ["calendar"] as const,
  list: ["calendar", "list"] as const,
  events: (from: number, to: number) => ["calendar", "events", from, to] as const,
  event: (id: number, at: number | null) => ["calendar", "event", id, at] as const,
  search: (text: string) => ["calendar", "search", text] as const,
  invite: (message: number) => ["calendar", "invite", message] as const,
  status: ["pim", "status"] as const,
};

export function useCalendars(): { calendars: Calendar[]; isLoading: boolean } {
  const q = useQuery({ queryKey: calendarKeys.list, queryFn: api.calendar.list });
  const { accounts } = useAccounts();
  const calendars = useMemo(
    () =>
      (q.data ?? [])
        .map((c) => {
          const account = accounts.find((a) => a.id === c.accountId);
          const color =
            c.color ?? (account ? accountColorCss(account.color) : "var(--muted-foreground)");
          return { ...c, ownColor: c.color, color, account };
        })
        // In the order of the accounts.
        .sort((a, b) => order(accounts, a) - order(accounts, b)),
    [q.data, accounts],
  );
  return { calendars, isLoading: q.isLoading };
}

const order = (accounts: Account[], c: { accountId: number }) =>
  accounts.findIndex((a) => a.id === c.accountId);

/** Where new events go. */
export function useDefaultCalendar(): Calendar | undefined {
  const { calendars } = useCalendars();
  const { defaultCalendar } = useSettings().calendar;
  const mine = calendars.filter((c) => !c.readOnly);
  return mine.find((c) => c.id === defaultCalendar) ?? mine.find((c) => c.primary) ?? mine[0];
}

/** The events that touch the days from `first` to `last`, both included. */
export function useEvents(first: Date, last: Date): { events: Occurrence[]; isLoading: boolean } {
  const { declined } = useSettings().calendar;
  // All-day events are in UTC: a day more on both sides covers any time zone.
  const from = first.getTime() - DAY;
  const to = last.getTime() + 2 * DAY;
  const q = useQuery({
    queryKey: calendarKeys.events(from, to),
    queryFn: () => api.calendar.events(from, to),
    placeholderData: keepPreviousData,
  });
  const events = useMemo(() => shown(q.data ?? [], declined), [q.data, declined]);
  return { events, isLoading: q.isLoading };
}

const shown = (events: Occurrence[], declined: boolean) =>
  events.filter((e) => e.status !== "cancelled" && (declined || e.myAnswer !== "declined"));

/** Stretches of `CHUNK_DAYS` days from number `from` to number `to`; 0 begins on `day`. */
export function useEventChunks(
  day: Date,
  from: number,
  to: number,
): { chunks: Occurrence[][]; loading: boolean } {
  const { declined } = useSettings().calendar;
  const combine = useCallback(
    (all: { data: Occurrence[] | undefined; isLoading: boolean }[]) => ({
      chunks: all.map((q) => shown(q.data ?? [], declined)),
      loading: all.some((q) => q.isLoading),
    }),
    [declined],
  );
  return useQueries({
    queries: Array.from({ length: to - from + 1 }, (_, i) => {
      const start = addDays(day, (from + i) * CHUNK_DAYS).getTime() - DAY;
      const end = addDays(day, (from + i + 1) * CHUNK_DAYS).getTime() + DAY;
      return {
        queryKey: calendarKeys.events(start, end),
        queryFn: () => api.calendar.events(start, end),
      };
    }),
    combine,
  });
}

export function useEventDetail(id: number, at: number | null, enabled = true) {
  return useQuery({
    queryKey: calendarKeys.event(id, at),
    queryFn: () => api.calendar.event(id, at),
    enabled,
    retry: false,
  });
}

export function usePimStatus() {
  return useQuery({ queryKey: calendarKeys.status, queryFn: api.calendar.status }).data ?? [];
}

export const PROBLEM_TEXT: Record<PimProblem, (api: string) => string> = {
  disabled: (name) =>
    `Nel tuo progetto Google Cloud non è attiva ${name}. Attivala, poi torna qui: riprovo da solo.`,
  missingScope: () =>
    "Google non ha dato a Flymail questo permesso. Ricollega l'account lasciando spuntate tutte le caselle.",
  auth: () => "Il server non accetta più la password: ricollega l'account.",
  offline: () => "Il server non risponde. Riprovo tra poco.",
  other: () => "La sincronizzazione non è riuscita. Riprovo tra poco.",
};

export function invalidateCalendar(client: QueryClient) {
  void client.invalidateQueries({ queryKey: calendarKeys.all });
}

function failed(e: unknown) {
  toast.error("Modifica non riuscita", {
    description: (e as CommandError | undefined)?.message || "Riprova.",
  });
}

/** Text of an event's notes: Google writes them as HTML. */
export function plainNotes(notes: string): string {
  if (!/<\/?(a|b|br|div|i|li|ol|p|span|u|ul)\b[^>]*>/i.test(notes)) return notes;
  const lines = notes
    .replace(/<br\s*\/?>|<\/(p|div|li|ul|ol)>/gi, "\n")
    .replace(/<li\b[^>]*>/gi, "- ");
  // Parsed apart from the page: nothing in it loads or runs.
  const text = new DOMParser().parseFromString(lines, "text/html").body.textContent ?? "";
  return text.replace(/\n{3,}/g, "\n\n").trim();
}

const SCOPES: Scope[] = ["one", "following", "all"];

export function useCalendarActions() {
  const client = useQueryClient();
  const { ask } = useCalendar.getState();

  /** Changes what is on screen at once; the backend's answer replaces it. */
  const patch = (e: Occurrence, change: (o: Occurrence) => Occurrence | null) => {
    client.setQueriesData<Occurrence[]>({ queryKey: ["calendar", "events"] }, (old) =>
      old?.flatMap((o) => (o.id === e.id && o.at === e.at ? (change(o) ?? []) : [o])),
    );
  };
  const attempt = async (work: () => Promise<unknown>): Promise<boolean> => {
    try {
      await work();
      return true;
    } catch (e) {
      failed(e);
      return false;
    } finally {
      invalidateCalendar(client);
    }
  };

  return {
    /** Another time for an event dragged on the calendar. */
    async reschedule(e: Occurrence, start: number, end: number, allDay = e.allDay) {
      if (start === e.start && end === e.end && allDay === e.allDay) return;
      patch(e, (o) => ({ ...o, start, end, allDay }));
      const scope =
        e.at === null
          ? "one"
          : await ask({
              title: "Spostare un evento che si ripete",
              text: `«${e.summary || "Senza titolo"}» si ripete. Che cosa vuoi spostare?`,
              choices: SCOPES,
              destructive: false,
            });
      if (scope === null) return invalidateCalendar(client);
      await attempt(async () => {
        const { fields, calendarId } = await api.calendar.event(e.id, e.at);
        const zone = fields.when.timeZone ?? Intl.DateTimeFormat().resolvedOptions().timeZone;
        const when = { start, end, allDay, timeZone: allDay ? null : zone };
        await api.calendar.update(e.id, e.at, scope, { ...fields, when }, calendarId);
      });
    },

    async remove(e: Pick<Occurrence, "id" | "at" | "summary" | "guests">): Promise<boolean> {
      const name = `«${e.summary || "Senza titolo"}»`;
      const scope = await ask({
        title: "Eliminare l'evento?",
        text:
          e.at !== null
            ? `${name} si ripete. Che cosa vuoi eliminare?`
            : `${name} verrà eliminato dal calendario${e.guests > 1 ? " e gli invitati saranno avvisati" : ""}.`,
        choices: e.at !== null ? SCOPES : ["one"],
        confirm: "Elimina",
        destructive: true,
      });
      if (scope === null) return false;
      const done = await attempt(() => api.calendar.remove(e.id, e.at, scope));
      if (done) toast.success("Evento eliminato", { duration: 2500 });
      return done;
    },

    async respond(e: Pick<Occurrence, "id" | "at">, answer: Answer, scope: Scope = "all") {
      return attempt(() => api.calendar.respond(e.id, e.at, scope, answer));
    },

    /** Returns false if it was not saved, so the editor stays open. */
    async save(
      target: { id: number; at: number | null } | null,
      fields: EventFields_Serialize,
      calendar: number,
      from: { calendar: number; ruleChanged: boolean } | null,
    ): Promise<boolean> {
      if (!target) return attempt(() => api.calendar.create(calendar, fields));
      let scope: Scope | null = "one";
      if (target.at !== null) {
        const moved = from !== null && from.calendar !== calendar;
        // A new rule or another calendar makes no sense for one day alone.
        const choices: Scope[] = moved
          ? ["all"]
          : from?.ruleChanged
            ? ["following", "all"]
            : SCOPES;
        scope = await ask({
          title: "Modificare un evento che si ripete",
          text: moved
            ? "Passeranno all'altro calendario tutte le ripetizioni."
            : "Che cosa vuoi modificare?",
          choices,
          confirm: "Sposta tutte",
          destructive: false,
        });
      }
      if (scope === null) return false;
      const chosen = scope;
      return attempt(() => api.calendar.update(target.id, target.at, chosen, fields, calendar));
    },
  };
}
