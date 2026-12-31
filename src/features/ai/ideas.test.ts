import { beforeEach, describe, expect, it } from "vitest";

import { aboutOf, lookOf, searchWords } from "./doing";
import { askedBefore, forget, ideasFor, remember, shortName, type Facts } from "./ideas";

const NOTHING: Facts = {
  section: "mail",
  threads: [],
  waiting: [],
  newsletters: 0,
  notifications: 0,
  next: null,
  asked: [],
};
const texts = (f: Partial<Facts>) => ideasFor({ ...NOTHING, ...f }).map((i) => i.text);

describe("what to ask the AI", () => {
  it("starts from who is waiting and from what piles up", () => {
    const all = texts({
      waiting: [{ from: "Anna Bianchi", subject: "Re: Fwd: Relazione di gruppo" }],
      newsletters: 12,
    });
    expect(all[0]).toBe("Prepara una risposta a Anna su «Relazione di gruppo»");
    expect(all).toContain("Archivia le 12 newsletter da leggere");
  });

  it("never names what is not there", () => {
    const all = texts({ section: "home" }).join(" ");
    expect(all).not.toMatch(/undefined|null|newsletter|«/);
    expect(texts({ section: "home" }).length).toBeGreaterThan(0);
  });

  it("speaks of the open message, or of the selected ones", () => {
    const one = { from: "Luca Verdi", subject: "Cena", person: true, invite: false };
    expect(texts({ threads: [one] })).toContain("Rispondi a Luca che va bene e ringrazia");
    expect(texts({ threads: [one, one, one] })[0]).toContain("queste 3 conversazioni");
    const shop = { ...one, from: "Negozio", person: false };
    expect(texts({ threads: [shop] }).join()).not.toContain("Rispondi");
  });

  it("offers again what the user asked, without repeating itself", () => {
    const own = "Che cosa ha scritto la segreteria?";
    const all = texts({ asked: [own, "chi aspetta ancora una mia risposta?"] });
    expect(all.at(-1)).toBe(own);
    expect(new Set(all.map((t) => t.toLowerCase())).size).toBe(all.length);
    expect(all.length).toBeLessThanOrEqual(5);
  });

  it("calls people by name and offices in full", () => {
    expect(shortName("Anna Bianchi")).toBe("Anna");
    expect(shortName("Segreteria PoliTo")).toBe("Segreteria PoliTo");
    expect(shortName("anna.bianchi")).toBe("anna.bianchi");
  });
});

describe("what the user asked before", () => {
  beforeEach(() => localStorage.clear());

  it("puts first what comes back often", () => {
    remember("Archivia le notifiche vecchie");
    remember("Archivia le notifiche vecchie");
    remember("Che cosa ho domani?");
    expect(askedBefore()).toEqual(["Archivia le notifiche vecchie", "Che cosa ho domani?"]);
    forget("Archivia le notifiche vecchie");
    expect(askedBefore()).toEqual(["Che cosa ho domani?"]);
  });

  it("does not keep what only made sense then", () => {
    remember("Rispondi a questa mail");
    remember("ok");
    expect(askedBefore()).toEqual([]);
  });
});

describe("the steps of the AI in words", () => {
  it("translates the searches", () => {
    expect(searchWords('is:unread from:anna "gruppo 7" newer_than:7d')).toBe(
      "«gruppo 7», non letti, da anna, ultimi 7 giorni",
    );
    expect(searchWords("in:inbox")).toBe("");
  });

  it("says what each step is about", () => {
    expect(aboutOf({ subject: "Cena" })).toBe("«Cena»");
    expect(aboutOf({ start: "2027-01-04T15:00", end: "2027-01-04T16:00" })).toBe("4 gen");
    expect(aboutOf({ ids: ["a", "b"] })).toBe("2 in tutto");
    expect(aboutOf({})).toBe("");
  });

  it("does not say sent before it is", () => {
    const d = { id: 1, tool: "send_message", args: {}, state: "done" } as const;
    expect(lookOf({ ...d, step: null, state: "ready" }).text).toBe("Messaggio pronto");
    expect(lookOf({ ...d, step: 4 }).text).toBe("Messaggio inviato");
    expect(lookOf({ ...d, step: 4, state: "failed" }).text).toContain("non riuscito");
  });
});
