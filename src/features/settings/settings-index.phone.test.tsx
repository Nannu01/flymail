/** The same as `settings-index.test.tsx`, on a phone: other settings, and pages one at a time. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { TooltipProvider } from "@/components/ui/tooltip";
import { useMail } from "@/features/mail/store";
import { goBack } from "@/lib/phone";

import { NOT_HERE, SECTIONS } from "./sections";
import { SettingsDialog } from "./settings-dialog";
import { searchSettings, SETTINGS_INDEX } from "./settings-index";

vi.hoisted(() => {
  Object.defineProperty(navigator, "userAgent", { value: "Mozilla/5.0 (Linux; Android 16)" });
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
});

const SOMETIMES = [
  // With the Claude of the computer.
  "Impegno",
  "Modello di Claude",
  "Prova il collegamento",
  "Sfoca lo sfondo",
  "Dati condivisi",
  "Nome di questo dispositivo",
  "Collega un altro dispositivo",
  "Cambia il codice",
  "Disattiva la sincronizzazione",
];
const NOT_LISTED: Record<string, string[] | undefined> = {
  appearance: ["Home"],
  notifications: ["Gmail", "PoliTo", "iCloud", "TimMail"],
};

const show = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <TooltipProvider>
        <SettingsDialog />
      </TooltipProvider>
    </QueryClientProvider>,
  );
const settled = () => act(() => new Promise((done) => setTimeout(done, 50)));

it("has the same sections as a computer, and says which do not apply", () => {
  expect(Object.keys(NOT_HERE)).toEqual(["shortcuts", "agents"]);
  expect(SECTIONS.map((s) => s.id)).toEqual(
    expect.arrayContaining(["phone", ...Object.keys(NOT_HERE)]),
  );
  act(() => useMail.getState().setSettingsOpen(true, "shortcuts"));
  const { unmount } = show();
  expect(screen.getByText("Non si applica a questo dispositivo")).toBeTruthy();
  unmount();
  expect(searchSettings("mailto")).toEqual([]);
});

it.each(SECTIONS.map((s) => s.id))("knows what is in %s", async (id) => {
  act(() => useMail.getState().setSettingsOpen(true, id));
  const { unmount } = show();
  await settled();
  const shown = [...document.querySelectorAll("[data-setting]")]
    .map((el) => el.getAttribute("data-setting")!)
    .filter((l) => !NOT_LISTED[id]?.includes(l));
  unmount();
  const listed = SETTINGS_INDEX.filter((e) => e.section === id).map((e) => e.label);
  expect(listed.filter((l) => !SOMETIMES.includes(l)).sort()).toEqual(shown.sort());
});

it("goes back from a page to the list, then out", async () => {
  act(() => useMail.getState().setSettingsOpen(true, "gestures"));
  show();
  await settled();
  expect(screen.getByRole("heading", { name: "Gesti" })).toBeTruthy();
  act(() => void expect(goBack()).toBe(true));
  await settled();
  expect(useMail.getState().settingsOpen).toBe(true);
  expect(
    document.querySelector("nav[aria-label='Sezioni delle impostazioni']")!.className,
  ).not.toMatch(/\bhidden\b/);
  act(() => void expect(goBack()).toBe(true));
  await settled();
  expect(useMail.getState().settingsOpen).toBe(false);
  expect(goBack()).toBe(false);
});
