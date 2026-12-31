/** UI state of the calendar. Data lives in `data.ts`. */
import { create } from "zustand";

import type {
  Attendee_Serialize,
  CalendarView,
  EventFields_Serialize,
  Occurrence_Serialize,
  Scope,
} from "@/lib/bindings";

import { stepOf } from "./navigate";
import { startOfDay } from "./time";

/** What the editor opens: an event that exists, or the beginning of a new one. */
export type EditorTarget =
  | { kind: "event"; id: number; at: number | null }
  | {
      kind: "new";
      /** Tells two new events apart. */
      key: number;
      start: number;
      end: number;
      allDay: boolean;
      summary?: string;
      attendees?: Attendee_Serialize[];
      /** Everything about it, from the event it is a copy of. */
      copy?: { fields: EventFields_Serialize; calendar: number };
    };

/** A question before a change: which occurrences of a repeating event, or just a yes. */
export type Question = {
  title: string;
  text: string;
  /** `one` alone is a simple confirmation. */
  choices: Scope[];
  destructive: boolean;
  /** Text of the only button, when there is nothing to choose. */
  confirm?: string;
  answer: (scope: Scope | null) => void;
};

type CalendarState = {
  /** The day the views are built around. */
  day: Date;
  editor: EditorTarget | null;
  /** The event whose details are open. */
  open: string | null;
  question: Question | null;
  /** Changes whenever the user goes somewhere, even to the day they had chosen before. */
  jumps: number;
  /** The day at the top of the agenda, which scrolls away from the chosen one. */
  agendaDay: Date | null;
  setDay: (day: Date) => void;
  showAgendaDay: (day: Date) => void;
  /** To the period before or after the one on screen. */
  step: (view: CalendarView, direction: 1 | -1) => void;
  setOpen: (key: string | null) => void;
  edit: (target: EditorTarget | null) => void;
  /** Opens the editor on a new event. */
  startNew: (event: Omit<Extract<EditorTarget, { kind: "new" }>, "kind" | "key">) => void;
  ask: (question: Omit<Question, "answer">) => Promise<Scope | null>;
};

let nextKey = 1;

export const useCalendar = create<CalendarState>((set, get) => ({
  day: startOfDay(new Date()),
  editor: null,
  open: null,
  question: null,
  jumps: 0,
  agendaDay: null,
  setDay: (day) =>
    set((s) => ({ day: startOfDay(day), agendaDay: null, jumps: s.jumps + 1, open: null })),
  showAgendaDay: (day) => {
    if (get().agendaDay?.getTime() !== day.getTime()) set({ agendaDay: day });
  },
  step: (view, direction) => {
    const { day, agendaDay, setDay } = get();
    setDay(stepOf(view, view === "agenda" ? (agendaDay ?? day) : day, direction));
  },
  setOpen: (open) => set({ open }),
  edit: (editor) => set({ editor, open: null }),
  startNew: (event) => set({ editor: { kind: "new", key: nextKey++, ...event }, open: null }),
  ask: (question) =>
    new Promise((resolve) => {
      get().question?.answer(null);
      set({
        question: {
          ...question,
          answer: (scope) => {
            set({ question: null });
            resolve(scope);
          },
        },
      });
    }),
}));

/** Tells the occurrences on screen apart. */
export const keyOfEvent = (e: Pick<Occurrence_Serialize, "id" | "at">) => `${e.id}:${e.at ?? ""}`;
