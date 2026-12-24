/** Times proposed by "Ricorda dopo…" (docs/UI_SPEC.md §4.4). */
export type SnoozeChoice = { label: string; at: Date };

export function snoozeChoices(now: Date = new Date()): SnoozeChoice[] {
  const at = (days: number, hour: number) =>
    new Date(now.getFullYear(), now.getMonth(), now.getDate() + days, hour);
  const day = now.getDay();
  const out: SnoozeChoice[] = [];
  if (now.getHours() < 21) {
    const later = new Date(now.getTime() + 2 * 3_600_000);
    later.setSeconds(0, 0);
    out.push({ label: "Tra due ore", at: later });
  }
  if (now.getHours() < 17) out.push({ label: "Stasera", at: at(0, 19) });
  out.push({ label: "Domani mattina", at: at(1, 8) });
  // On Friday "tomorrow" is already the weekend.
  if (day >= 1 && day <= 4) out.push({ label: "Nel fine settimana", at: at(6 - day, 9) });
  const monday = (8 - day) % 7 || 7;
  if (monday > 1 && monday < 7) out.push({ label: "Lunedì mattina", at: at(monday, 8) });
  out.push({ label: "Tra una settimana", at: at(7, 8) });
  return out;
}

const time = new Intl.DateTimeFormat("it-IT", { hour: "2-digit", minute: "2-digit" });
const weekday = new Intl.DateTimeFormat("it-IT", { weekday: "short", day: "numeric" });
const date = new Intl.DateTimeFormat("it-IT", { day: "numeric", month: "short" });

/** `oggi 19:00`, `domani 08:00`, `lun 28, 08:00`, `12 gen, 08:00`. */
export function snoozeWhen(at: number, now: Date = new Date()): string {
  const d = new Date(at);
  const midnight = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((midnight(d) - midnight(now)) / 86_400_000);
  if (days === 0) return `oggi ${time.format(d)}`;
  if (days === 1) return `domani ${time.format(d)}`;
  return `${(days > 1 && days < 7 ? weekday : date).format(d)}, ${time.format(d)}`;
}
