import type { EventFields_Serialize } from "@/lib/bindings";

import { LOCAL_ZONE } from "./time";

/** An event with nothing but its time. */
export function emptyFields(start: number, end: number, allDay = false): EventFields_Serialize {
  return {
    summary: "",
    description: "",
    location: "",
    when: { start, end, allDay, timeZone: allDay ? null : LOCAL_ZONE },
    recurrence: [],
    attendees: [],
    reminders: null,
    busy: true,
  };
}
