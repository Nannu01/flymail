import { describe, expect, it } from "vitest";

import { languageOf, wordsOf } from "./language";
import { parseRef, pieces } from "./open";

describe("the language of a message", () => {
  it("is told from its common words", () => {
    expect(
      languageOf("Ciao, ti mando la bozza della relazione: dimmi se per te va bene, grazie mille"),
    ).toBe("it");
    expect(
      languageOf("Thank you for your order. We will send you an email when the package is ready"),
    ).toBe("en");
    expect(
      languageOf(
        "Bonjour, nous vous remercions pour votre commande et vous souhaitons une journée",
      ),
    ).toBe("fr");
  });

  it("is not guessed when there is too little to go by", () => {
    expect(languageOf("Ok, a domani")).toBeNull();
    expect(
      languageOf("FR 9612 KT4R9P 4 12A Trenitalia Torino Milano Roma Napoli Bari ".repeat(3)),
    ).toBeNull();
  });

  it("does not read the styles", () => {
    expect(wordsOf("<style>p{color:red}</style><p>Ciao <b>Mario</b></p>").trim()).toBe(
      "Ciao Mario",
    );
  });
});

describe("what the AI refers to", () => {
  it("is a conversation or an event, nothing else", () => {
    expect(parseRef("thr_12")).toEqual({ kind: "thread", id: 12 });
    expect(parseRef("evt_5@1767000000000")).toEqual({ kind: "event", id: 5, at: 1767000000000 });
    expect(parseRef("https://example.com")).toBeNull();
    expect(parseRef("thr_12x")).toBeNull();
  });

  it("becomes a link in the text, while a web address is only its words", () => {
    expect(pieces("Vedi [Esame](thr_3) e [qui](https://example.com).")).toEqual([
      { text: "Vedi " },
      { text: "Esame", ref: { kind: "thread", id: 3 } },
      { text: " e " },
      { text: "qui" },
      { text: "." },
    ]);
  });
});
