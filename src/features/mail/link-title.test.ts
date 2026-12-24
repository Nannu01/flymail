import { describe, expect, it } from "vitest";

import { linkTitle } from "./link-title";

describe("linkTitle", () => {
  it("shows the real address", () => {
    expect(linkTitle("Leggi tutto", "https://example.org/a")).toBe("https://example.org/a");
    expect(linkTitle("www.example.org/a", "https://example.org/a")).toBe("https://example.org/a");
    expect(linkTitle("example.org", "https://click.example.org/x")).not.toContain("Attenzione");
    expect(linkTitle("anna@example.it", "mailto:anna@example.it")).toBe("mailto:anna@example.it");
  });

  it("warns when the text shows another site", () => {
    expect(linkTitle("https://banca.it/login", "https://banca.it.evil.example/")).toContain(
      "Attenzione",
    );
    expect(linkTitle("banca.it", "https://evilbanca.it/")).toContain("evilbanca.it");
  });
});
