/** What only the phone's interface remembers. */
import { create } from "zustand";
import { persist } from "zustand/middleware";

import type { CalendarView } from "@/lib/bindings";

type PhoneState = {
  /** The side menu: folders, calendars, address books. */
  menu: boolean;
  /** The open conversation was chosen in the Home: going back returns there. */
  fromHome: boolean;
  /** Not the one of the computers, which is shared between the devices. */
  calendarView: CalendarView;
  setMenu: (open: boolean) => void;
  setFromHome: (v: boolean) => void;
  setCalendarView: (v: CalendarView) => void;
};

export const usePhoneUi = create<PhoneState>()(
  persist(
    (set) => ({
      menu: false,
      fromHome: false,
      calendarView: "agenda",
      setMenu: (menu) => set({ menu }),
      setFromHome: (fromHome) => set({ fromHome }),
      setCalendarView: (calendarView) => set({ calendarView }),
    }),
    { name: "flymail.phone", partialize: ({ calendarView }) => ({ calendarView }) },
  ),
);
