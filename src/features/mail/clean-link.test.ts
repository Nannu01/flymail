import { describe, expect, it } from "vitest";

import { cleanLink } from "./clean-link";

describe("cleanLink", () => {
  it("takes away only what follows the reader", () => {
    expect(cleanLink("https://a.it/x?utm_source=n&id=3&fbclid=Q#p")).toBe("https://a.it/x?id=3#p");
    expect(cleanLink("https://a.it/x?utm_source=n&utm_medium=email")).toBe("https://a.it/x");
  });
  it("leaves the rest exactly as it was", () => {
    for (const url of [
      "https://a.it/x?sig=a%2Bb+c==&q=caff%C3%A8",
      "https://a.it/x?next=https://b.it/?utm_source=n",
      "https://a.it/x?%E0%A4%A=1",
      "mailto:a@b.it?subject=utm_source",
      "https://a.it/#/x?y",
    ])
      expect(cleanLink(url)).toBe(url);
  });
});
