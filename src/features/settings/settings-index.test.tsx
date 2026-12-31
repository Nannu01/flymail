import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, render } from "@testing-library/react";
import { beforeAll, describe, expect, it } from "vitest";

import { TooltipProvider } from "@/components/ui/tooltip";
import { useMail } from "@/features/mail/store";

import { SECTIONS } from "./sections";
import { SettingsDialog } from "./settings-dialog";
import { searchSettings, SETTINGS_INDEX } from "./settings-index";

/** Shown only when something else is on, or one per account. */
const SOMETIMES = [
  "Senza aprire la finestra",
  "Sfoca lo sfondo",
  "Dati condivisi",
  "Nome di questo dispositivo",
  "Collega il telefono",
  "Collega un altro dispositivo",
  "Cambia il codice",
  "Disattiva la sincronizzazione",
];
const NOT_LISTED: Record<string, string[] | undefined> = {
  // It only leads to another section.
  appearance: ["Home"],
  notifications: ["Gmail", "PoliTo", "iCloud", "TimMail"],
};

beforeAll(() => {
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
});

describe("search in the settings", () => {
  it.each(SECTIONS.map((s) => s.id))("knows what is in %s", async (id) => {
    act(() => useMail.getState().setSettingsOpen(true, id));
    const { unmount } = render(
      <QueryClientProvider client={new QueryClient()}>
        <TooltipProvider>
          <SettingsDialog />
        </TooltipProvider>
      </QueryClientProvider>,
    );
    await act(() => new Promise((done) => setTimeout(done, 50)));
    const shown = [...document.querySelectorAll("[data-setting]")]
      .map((el) => el.getAttribute("data-setting")!)
      .filter((l) => !NOT_LISTED[id]?.includes(l));
    unmount();
    const listed = SETTINGS_INDEX.filter((e) => e.section === id).map((e) => e.label);
    expect(listed.filter((l) => !SOMETIMES.includes(l)).sort()).toEqual(shown.sort());
  });

  it("finds by name, by other words and without accents", () => {
    expect(searchSettings("densita")[0]).toEqual({ section: "appearance", label: "Densità" });
    expect(searchSettings("mailto")[0]?.label).toBe("App predefinita per la posta");
    // What goes to Claude, and what Claude may do here.
    expect(searchSettings("claude")[0]?.label).toBe("Invia i testi a Claude");
    expect(searchSettings("claude").map((r) => r.section)).toContain("agents");
    expect(searchSettings("zzz")).toEqual([]);
  });
});
