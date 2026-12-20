const time = new Intl.DateTimeFormat("it-IT", { hour: "2-digit", minute: "2-digit" });
const weekday = new Intl.DateTimeFormat("it-IT", { weekday: "short" });
const dayMonth = new Intl.DateTimeFormat("it-IT", { day: "numeric", month: "short" });
const full = new Intl.DateTimeFormat("it-IT", {
  day: "2-digit",
  month: "2-digit",
  year: "2-digit",
});
const long = new Intl.DateTimeFormat("it-IT", {
  weekday: "long",
  day: "numeric",
  month: "long",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
});

function startOfDay(d: Date): number {
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}

/** Compact list date: "10:42", "ieri", "lun", "18 dic", "18/12/25". */
export function listDate(ms: number, now: Date = new Date()): string {
  const d = new Date(ms);
  const days = Math.round((startOfDay(now) - startOfDay(d)) / 86_400_000);
  if (days <= 0) return time.format(d);
  if (days === 1) return "ieri";
  if (days < 7) return weekday.format(d).replace(".", "");
  if (d.getFullYear() === now.getFullYear()) return dayMonth.format(d).replace(".", "");
  return full.format(d);
}

export function longDate(ms: number): string {
  return long.format(new Date(ms));
}
