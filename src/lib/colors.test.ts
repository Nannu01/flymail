import { ACCOUNT_PALETTE, accountColorCss, nextFreeColor } from "./colors";

describe("account colors", () => {
  it("has 12 distinct palette entries", () => {
    expect(new Set(ACCOUNT_PALETTE.map((p) => p.id)).size).toBe(12);
  });
  it("proposes the first unused color", () => {
    expect(nextFreeColor([])).toBe("palette:blue");
    expect(nextFreeColor(["palette:blue", "palette:indigo"])).toBe("palette:violet");
  });
  it("accepts well-formed custom colors only", () => {
    expect(accountColorCss("oklch(0.6 0.1 40)")).toBe(
      "oklch(calc(0.6 + var(--account-dl)) 0.1 40)",
    );
    expect(accountColorCss("oklch(0.6 0.1 40); background: url(x)" as "oklch(x)")).toBe(
      "var(--muted-foreground)",
    );
  });
});
