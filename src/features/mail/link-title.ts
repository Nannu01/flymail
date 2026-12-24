/** Host written in a link's text, when the text looks like an address. */
function hostIn(text: string): string | null {
  const m = /^(?:https?:\/\/)?((?:[\p{L}\d-]+\.)+\p{L}{2,})(?:[/:?#]\S*)?$/iu.exec(text.trim());
  return m?.[1]?.toLowerCase().replace(/^www\./, "") ?? null;
}

/** Tooltip of a link in a message: where it really goes, and a warning if the text lies. */
export function linkTitle(text: string, href: string): string {
  if (!/^https?:/i.test(href)) return href;
  let host: string;
  try {
    host = new URL(href).hostname.toLowerCase().replace(/^www\./, "");
  } catch {
    return href;
  }
  const shown = hostIn(text);
  if (shown === null || host === shown || host.endsWith(`.${shown}`)) return href;
  return `Attenzione: il testo dice “${shown}” ma il link porta a “${host}”\n${href}`;
}
