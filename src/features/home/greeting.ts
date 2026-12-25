/** Words and light of the Home, by the time of day. */
export type Moment = "night" | "morning" | "afternoon" | "evening";

export function momentOf(now: number): Moment {
  const h = new Date(now).getHours();
  if (h < 5 || h >= 22) return "night";
  if (h < 13) return "morning";
  return h < 18 ? "afternoon" : "evening";
}

const GREETING: Record<Moment, string> = {
  // "Buonanotte" would sound like a goodbye.
  night: "Buonasera",
  morning: "Buongiorno",
  afternoon: "Buon pomeriggio",
  evening: "Buonasera",
};

export function greeting(now: number, name: string | null | undefined): string {
  const hello = GREETING[momentOf(now)];
  const first = name?.trim().split(/\s+/)[0];
  return first && !first.includes("@") ? `${hello}, ${first}` : hello;
}

/** One line about the day: "3 messaggi da persone e 2 impegni". */
export function summary(people: number, events: number): string {
  const parts = [
    people > 0 && (people === 1 ? "un messaggio da leggere" : `${people} messaggi da leggere`),
    events > 0 && (events === 1 ? "un impegno in arrivo" : `${events} impegni in arrivo`),
  ].filter(Boolean);
  if (parts.length === 0) return "Niente di urgente: la giornata è tua.";
  return `Hai ${parts.join(" e ")}.`;
}
