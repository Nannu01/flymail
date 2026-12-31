import { describe, expect, it } from "vitest";

import { aiError, asParagraphs, linesOf } from "./data";

describe("what the model answers", () => {
  it("tells sentences from points", () => {
    expect(linesOf("Una frase.\n\n- Entro giovedì\n• Aula 5")).toEqual([
      { point: false, text: "Una frase." },
      { point: true, text: "Entro giovedì" },
      { point: true, text: "Aula 5" },
    ]);
  });

  it("stays text in the editor", () => {
    expect(asParagraphs("Ciao <b>Luca</b>,\n\na presto & grazie\n")).toBe(
      "<p>Ciao &lt;b&gt;Luca&lt;/b&gt;,</p><p></p><p>a presto &amp; grazie</p>",
    );
  });

  it("says what to do when there is no answer", () => {
    expect(aiError({ kind: "aiSignIn" }, "claude")).toContain("accedi");
    expect(aiError({ kind: "aiBusy" }, "nano")).toContain("qualche minuto");
    expect(aiError(new Error("x"), "claude")).toContain("riprova");
  });
});
