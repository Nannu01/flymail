import { usePhoneUi } from "@/features/phone/store";
import type { CalendarView } from "@/lib/bindings";
import { isPhone } from "@/lib/platform";
import { useSettings, useUpdateSettings } from "@/lib/settings";

/** The chosen view: a phone has its own, the computers share theirs. */
export function useCalendarView(): [CalendarView, (v: CalendarView) => void] {
  const { view } = useSettings().calendar;
  const { setCalendar } = useUpdateSettings();
  const own = usePhoneUi((s) => s.calendarView);
  const setOwn = usePhoneUi((s) => s.setCalendarView);
  return isPhone ? [own, setOwn] : [view, (v) => setCalendar({ view: v })];
}
