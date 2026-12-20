import { personOf, type Message } from "./types";

/** "a me, Anna e altri 2" */
export function recipientsLine(m: Pick<Message, "to" | "cc">, me: string): string {
  const all = [...m.to, ...m.cc];
  if (all.length === 0) return "";
  const names = all.map((a) =>
    a.email.toLowerCase() === me.toLowerCase() ? "me" : personOf(a).name.split(" ")[0]!,
  );
  names.sort((a, b) => (a === "me" ? -1 : b === "me" ? 1 : 0));
  const shown = names.slice(0, 2);
  const rest = names.length - shown.length;
  return `a ${shown.join(", ")}${rest > 0 ? ` e altri ${rest}` : ""}`;
}
