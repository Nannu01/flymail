import { formatSize, kindOf, middleTruncate } from "./attachments";

describe("kindOf", () => {
  it.each([
    ["Relazione.PDF", "", "pdf"],
    ["foto.heic", "", "image"],
    ["dati.xlsx", "", "spreadsheet"],
    ["invito.ics", "", "calendar"],
    ["senza-estensione", "image/png", "image"],
    ["misterioso.bin", "", "other"],
  ])("%s (%s) → %s", (name, mime, kind) => {
    expect(kindOf(name, mime)).toBe(kind);
  });

  it("flags executables even behind a harmless MIME type", () => {
    expect(kindOf("fattura.pdf.exe", "application/pdf")).toBe("executable");
    expect(kindOf("setup.dmg", "image/png")).toBe("executable");
  });
});

describe("middleTruncate", () => {
  it("leaves short names alone", () => {
    expect(middleTruncate("a.pdf")).toBe("a.pdf");
  });
  it("keeps the extension visible", () => {
    const out = middleTruncate("Relazione_di_laboratorio_finale_v2.docx", 22);
    expect(out).toHaveLength(22);
    expect(out.endsWith("_v2.docx")).toBe(true);
    expect(out).toContain("…");
  });
});

describe("formatSize", () => {
  it.each([
    [512, "512 B"],
    [2048, "2 KB"],
    [1536, "1,5 KB"],
    [5 * 1024 * 1024, "5 MB"],
  ])("%i → %s", (bytes, text) => {
    expect(formatSize(bytes)).toBe(text);
  });
});
