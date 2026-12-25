/** UI state of the calendar. Data lives in `data.ts`. */
import { create } from "zustand";

import type { Attendee_Serialize, Occurrence_Serialize, Scope } from "@/lib/bindings";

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
  setDay: (day: Date) => void;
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
  setDay: (day) => set({ day: startOfDay(day), open: null }),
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
