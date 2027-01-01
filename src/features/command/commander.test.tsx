import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeAll, expect, it, vi } from "vitest";

import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { TooltipProvider } from "@/components/ui/tooltip";
import { useMail } from "@/features/mail/store";
import { api } from "@/lib/tauri";

import { Commander } from "./commander";

vi.mock("@/lib/platform", async (original) => ({
  ...(await original<typeof import("@/lib/platform")>()),
  isPhone: true,
}));

beforeAll(async () => {
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };
  const s = await api.getSettings();
  await api.saveSettings({ ...s, ai: { ...s.ai, buttons: true, claude: true } });
});

it("stays open on a phone when the menu that opened it takes the focus back", async () => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <TooltipProvider>
        <DropdownMenu>
          <DropdownMenuTrigger>Altro</DropdownMenuTrigger>
          <DropdownMenuContent>
            <DropdownMenuItem onSelect={() => useMail.getState().setCommander(true, "", "ai")}>
              Chiedi altro…
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
        <Commander />
      </TooltipProvider>
    </QueryClientProvider>,
  );
  act(() => void fireEvent.keyDown(screen.getByText("Altro"), { key: "Enter" }));
  const item = await screen.findByText("Chiedi altro…");
  act(() => void fireEvent.click(item));
  await waitFor(() => expect(screen.queryByText("Chiedi altro…")).toBeNull());
  // The menu gives the focus back a moment after it is gone.
  await act(() => new Promise((done) => setTimeout(done, 100)));
  expect(useMail.getState().commander.open).toBe(true);
  // And who writes is heard at once.
  expect(document.activeElement).toBe(screen.getByRole("textbox"));
});
