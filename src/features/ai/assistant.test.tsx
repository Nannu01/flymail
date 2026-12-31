import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeAll, expect, it } from "vitest";

import { TooltipProvider } from "@/components/ui/tooltip";
import { api } from "@/lib/tauri";

import { Assistant } from "./assistant";

beforeAll(async () => {
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
  const s = await api.getSettings();
  await api.saveSettings({ ...s, ai: { ...s.ai, buttons: true, claude: true } });
});

it("offers something to ask only until the user writes", async () => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <TooltipProvider>
        <Assistant initial="" onBack={() => {}} onClose={() => {}} />
      </TooltipProvider>
    </QueryClientProvider>,
  );
  await screen.findByRole("list", { name: "Proposte" }, { timeout: 5000 });
  const box = screen.getByRole("textbox");
  act(() => void fireEvent.change(box, { target: { value: "Archivia" } }));
  await waitFor(() => expect(screen.queryByRole("list", { name: "Proposte" })).toBeNull());
  act(() => void fireEvent.change(box, { target: { value: "" } }));
  await screen.findByRole("list", { name: "Proposte" });
});
