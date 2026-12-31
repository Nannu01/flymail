/** Opens what the AI talks about: `thr_12`, `evt_5`, `evt_5@1767000000000`. */
import { useCalendar } from "@/features/calendar/store";
import { fromUtcDay } from "@/features/calendar/time";
import { useMail } from "@/features/mail/store";
import { api } from "@/lib/tauri";

export type Ref = { kind: "thread"; id: number } | { kind: "event"; id: number; at: number | null };

export function parseRef(ref: string): Ref | null {
  const thread = /^thr_(\d+)$/.exec(ref);
  if (thread) return { kind: "thread", id: Number(thread[1]) };
  const event = /^evt_(\d+)(?:@(\d+))?$/.exec(ref);
  if (event) return { kind: "event", id: Number(event[1]), at: event[2] ? Number(event[2]) : null };
  return null;
}

export async function openRef(ref: Ref): Promise<void> {
  const mail = useMail.getState();
  mail.setSettingsOpen(false);
  if (ref.kind === "thread") {
    mail.setFolder("all:inbox");
    mail.select(ref.id);
    return;
  }
  const detail = await api.calendar.event(ref.id, ref.at).catch(() => null);
  mail.setSection("calendar");
  if (!detail) return;
  const { start, allDay } = detail.fields.when;
  const at = ref.at ?? start;
  useCalendar.getState().setDay(allDay ? fromUtcDay(at) : new Date(at));
}

export type Piece = { text: string; ref?: Ref };

/** Text with links to conversations and events, as `[titolo](thr_12)`. Any other link is only
 * its words: the model does not send the user anywhere. */
export function pieces(text: string): Piece[] {
  const out: Piece[] = [];
  let from = 0;
  // What does not exist yet has no id, and the model may leave its brackets.
  const plain = (s: string) => s.replace(/\[([^\]\n]+)\]/g, "«$1»");
  for (const m of text.matchAll(/\[([^\]\n]+)\]\(([^)\s]+)\)/g)) {
    if (m.index > from) out.push({ text: plain(text.slice(from, m.index)) });
    const ref = parseRef(m[2]!);
    out.push(ref ? { text: m[1]!, ref } : { text: m[1]! });
    from = m.index + m[0].length;
  }
  if (from < text.length) out.push({ text: plain(text.slice(from)) });
  return out;
}
