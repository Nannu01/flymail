/** Reading the addresses people type or paste in the recipient fields. */
import type { Address_Serialize } from "@/lib/bindings";

export type Address = Address_Serialize;

export function isEmail(text: string): boolean {
  return /^[^\s@<>,;"]+@[^\s@<>,;"]+\.[^\s@<>,;".]+$/.test(text);
}

/** Splits on commas, semicolons and new lines, but not inside quotes: `"Rossi, Mario" <m@x.it>`. */
function pieces(text: string): string[] {
  const out: string[] = [];
  let current = "";
  let quoted = false;
  for (const c of text) {
    if (c === '"') quoted = !quoted;
    if (!quoted && /[,;\n\r\t]/.test(c)) {
      out.push(current);
      current = "";
    } else {
      current += c;
    }
  }
  out.push(current);
  return out.map((p) => p.trim()).filter(Boolean);
}

/** `invalid` keeps what is not an address, so that nothing typed gets lost. */
export function parseAddresses(text: string): { valid: Address[]; invalid: string[] } {
  const valid: Address[] = [];
  const invalid: string[] = [];
  for (const piece of pieces(text)) {
    const named = /^(.*?)<\s*([^<>\s]+)\s*>$/.exec(piece);
    const email = (named ? named[2]! : piece).replace(/^mailto:/i, "");
    if (isEmail(email)) {
      const name =
        named?.[1]
          ?.trim()
          .replace(/^["']|["']$/g, "")
          .trim() ?? "";
      valid.push({ name: name || null, email });
      continue;
    }
    // A plain list separated by spaces: "a@x.it b@y.it".
    const words = piece.split(/\s+/);
    if (words.length > 1 && words.every(isEmail)) {
      valid.push(...words.map((w) => ({ name: null, email: w })));
    } else {
      invalid.push(piece);
    }
  }
  return { valid, invalid };
}

export function addUnique(list: Address[], more: Address[]): Address[] {
  const out = [...list];
  for (const a of more) {
    if (!out.some((x) => x.email.toLowerCase() === a.email.toLowerCase())) out.push(a);
  }
  return out;
}

const domainOf = (email: string) => email.split("@")[1]?.toLowerCase() ?? "";

/** Recipients outside the sender's domain; none when the sender uses a public provider. */
export function outsiders(from: string, recipients: Address[]): Address[] {
  const own = domainOf(from);
  if (
    /^(gmail|googlemail|icloud|me|mac|outlook|hotmail|live|yahoo|libero|virgilio|tim|alice)\./.test(
      own,
    )
  )
    return [];
  // "studenti.example.it" and "example.it" are the same organization.
  const root = own.split(".").slice(-2).join(".");
  return recipients.filter((r) => {
    const d = domainOf(r.email);
    return d !== root && !d.endsWith(`.${root}`);
  });
}

export type Mailto = {
  to: Address[];
  cc: Address[];
  bcc: Address[];
  subject: string;
  body: string;
};

export function parseMailto(href: string): Mailto {
  const [path = "", query = ""] = href.replace(/^mailto:/i, "").split(/\?(.*)/s);
  // `+` is a plain character here, not a space.
  const params = new URLSearchParams(query.replace(/\+/g, "%2B"));
  const field = (name: string) => {
    for (const [k, v] of params) if (k.toLowerCase() === name) return v;
    return "";
  };
  let decoded = path;
  try {
    decoded = decodeURIComponent(path);
  } catch {
    // Not encoded properly: as it is.
  }
  return {
    to: parseAddresses([decoded, field("to")].filter(Boolean).join(",")).valid,
    cc: parseAddresses(field("cc")).valid,
    bcc: parseAddresses(field("bcc")).valid,
    subject: field("subject"),
    body: field("body"),
  };
}
