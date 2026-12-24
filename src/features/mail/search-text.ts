/** Removes one token (as typed, quotes included) from a search. */
export function removeToken(text: string, raw: string): string {
  // The backend turns typographic quotes into plain ones, with the same length.
  const plain = text.replace(/[“”]/g, '"');
  let from = 0;
  for (;;) {
    const at = plain.indexOf(raw, from);
    if (at < 0) return text;
    const end = at + raw.length;
    // Whole tokens only: `da:a` must not match inside `da:anna`.
    if ((at === 0 || /\s/.test(plain[at - 1]!)) && (end === plain.length || /\s/.test(plain[end]!)))
      return `${text.slice(0, at)}${text.slice(end)}`.replace(/\s+/g, " ").trim();
    from = at + 1;
  }
}
