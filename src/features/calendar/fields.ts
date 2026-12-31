import type { Call, EventFields_Serialize } from "@/lib/bindings";

import { LOCAL_ZONE } from "./time";

/** Takes a link away from a text, with the label it was written with. */
export function withoutCall(text: string, url: string): string {
  if (!text.includes(url)) return text;
  return text
    .replaceAll(`Videochiamata: ${url}`, "")
    .replaceAll(url, "")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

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
    call: null,
  };
}

/**
 * What a copy of an event starts from: once, even if the event repeats, and with nobody having
 * answered yet. The guests stay only if the event is the user's (`own`).
 */
export function copyOf(
  fields: EventFields_Serialize,
  own: boolean,
  me: string | undefined,
): EventFields_Serialize {
  return {
    ...fields,
    recurrence: [],
    attendees: own
      ? fields.attendees
          .filter((a) => a.email.toLowerCase() !== me?.toLowerCase())
          .map((a) => ({ ...a, answer: "needsAction" }))
      : [],
  };
}

export function callName(url: string): string {
  const host = URL.parse(url)?.hostname ?? "";
  if (host === "meet.google.com") return "Google Meet";
  if (host.endsWith("zoom.us")) return "Zoom";
  if (host.startsWith("teams.")) return "Microsoft Teams";
  if (host.endsWith("webex.com")) return "Webex";
  if (host === "facetime.apple.com") return "FaceTime";
  return host || "Videochiamata";
}

export const validCall = (call: Call | null) =>
  call?.kind !== "link" || URL.parse(call.url.trim())?.protocol === "https:";
