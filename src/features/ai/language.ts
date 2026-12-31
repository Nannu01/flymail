/** Whether a text is worth translating: a guess from the most common words, made here, without
 * asking anybody. */
const COMMON = {
  it: "il lo la gli di che per con non una del della sono questo questa anche come più ti è ciao grazie alle nel",
  en: "the of and to is you your for with this that are we our have from will be on at",
  fr: "le les des est vous nous pour dans une avec votre sur pas du et que ce au aux cette",
  es: "el los las de que para con una su por está usted nuestro gracias en se del más sus este",
  de: "der die das und ist sie wir für mit nicht ein eine ihre auf den von zu im werden ihr",
};
const SETS = Object.entries(COMMON).map(([id, words]) => [id, new Set(words.split(" "))] as const);

/** The language of a text, when it is long enough to tell. */
export function languageOf(text: string): keyof typeof COMMON | null {
  const words = text
    .slice(0, 4000)
    .toLowerCase()
    .match(/\p{L}+/gu);
  if (!words || words.length < 12) return null;
  const scores = SETS.map(
    ([id, set]) => [id, words.filter((w) => set.has(w)).length / words.length] as const,
  ).sort((a, b) => b[1] - a[1]);
  const [first, second] = scores;
  // Too few known words, or two languages as likely: better to say nothing.
  if (first![1] < 0.1 || first![1] < second![1] * 1.4) return null;
  return first![0] as keyof typeof COMMON;
}

/** The words of a message, without its styles. */
export function wordsOf(html: string): string {
  const doc = new DOMParser().parseFromString(html, "text/html");
  doc.querySelectorAll("style, script, head").forEach((el) => el.remove());
  return (doc.body.innerHTML ? doc.body.textContent : "") ?? "";
}
