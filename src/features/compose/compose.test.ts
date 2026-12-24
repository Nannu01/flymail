import { describe, expect, it } from "vitest";

import { addUnique, outsiders, parseAddresses, parseMailto } from "./addresses";
import { fill, laterChoices, mentionsAttachment, unresolved, variablesFor } from "./templates";

describe("addresses", () => {
  it("reads pasted lists", () => {
    const { valid, invalid } = parseAddresses(
      '"Rossi, Mario" <mario@example.it>; anna@example.it\nLuca Bianchi <luca@example.com>, boh',
    );
    expect(valid).toEqual([
      { name: "Rossi, Mario", email: "mario@example.it" },
      { name: null, email: "anna@example.it" },
      { name: "Luca Bianchi", email: "luca@example.com" },
    ]);
    expect(invalid).toEqual(["boh"]);
    expect(parseAddresses("a@x.it b@y.it").valid).toHaveLength(2);
    expect(parseAddresses("a@localhost, a@b@c.it, @x.it").valid).toEqual([]);
  });

  it("does not repeat a recipient", () => {
    const a = { name: null, email: "a@x.it" };
    expect(addUnique([a], [{ name: "A", email: "A@X.it" }])).toEqual([a]);
  });

  it("points out who is outside the organization", () => {
    const to = ["a@uni.it", "b@studenti.uni.it", "c@gmail.com", "d@finta-uni.it"].map((email) => ({
      name: null,
      email,
    }));
    expect(outsiders("me@studenti.uni.it", to).map((a) => a.email)).toEqual([
      "c@gmail.com",
      "d@finta-uni.it",
    ]);
    expect(outsiders("me@gmail.com", to)).toEqual([]);
  });

  it("reads mailto links", () => {
    expect(
      parseMailto("mailto:a%2Bb@x.it?subject=Ciao%20a%20tutti&cc=c@x.it&body=1+1%0Afine"),
    ).toEqual({
      to: [{ name: null, email: "a+b@x.it" }],
      cc: [{ name: null, email: "c@x.it" }],
      bcc: [],
      subject: "Ciao a tutti",
      body: "1+1\nfine",
    });
  });
});

describe("templates", () => {
  const now = new Date(2026, 11, 24, 10);

  it("fills what it knows and leaves the rest", () => {
    const vars = variablesFor({ name: "Anna De <Luca>", email: "anna@x.it" }, "Niccolò", now);
    expect(fill("<p>Ciao {{nome}} {{ cognome }}, {{data}} {{corso}}</p>", vars, true)).toBe(
      "<p>Ciao Anna De &lt;Luca&gt;, 24/12/2026 {{corso}}</p>",
    );
    expect(unresolved("{{corso}} e {{corso}}, {{nome}}")).toEqual(["{{corso}}", "{{nome}}"]);
    expect(fill("{{nome}}", variablesFor(undefined, null, now), false)).toBe("{{nome}}");
  });

  it("notices a missing attachment", () => {
    expect(mentionsAttachment("Trovi la relazione in allegato.")).toBe(true);
    expect(mentionsAttachment("Ti allego il file")).toBe(true);
    expect(mentionsAttachment("Un ballo allegro")).toBe(false);
  });

  it("suggests times in the future", () => {
    for (let day = 20; day < 27; day++) {
      for (const hour of [7, 13, 18, 23]) {
        const from = new Date(2026, 11, day, hour);
        const choices = laterChoices(from);
        expect(choices.length).toBeGreaterThan(0);
        for (const c of choices) expect(c.at.getTime()).toBeGreaterThan(from.getTime());
      }
    }
    expect(laterChoices(now).map((c) => c.label)).toEqual([
      "Stasera",
      "Domani mattina",
      "Domani pomeriggio",
      "Lunedì mattina",
    ]);
  });
});
