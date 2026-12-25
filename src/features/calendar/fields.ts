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
