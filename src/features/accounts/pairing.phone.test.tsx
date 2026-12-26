/** On a phone, the code of a computer read from the first step goes on with its account. */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { useMail } from "@/features/mail/store";

import { AccountWizard } from "./account-wizard";

vi.hoisted(() => {
  Object.defineProperty(navigator, "userAgent", { value: "Mozilla/5.0 (Linux; Android 16)" });
});

it("asks only for the password of the account in the code", async () => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AccountWizard />
    </QueryClientProvider>,
  );
  act(() => useMail.getState().openWizard());
  fireEvent.click(await screen.findByRole("button", { name: /Inquadra il codice/ }));
  await waitFor(() => expect(screen.getByLabelText("Password")).toBeTruthy());
  expect(screen.getByLabelText<HTMLInputElement>("Indirizzo email").value).toBe(
    "niccolo@esempio.it",
  );
  expect(screen.queryByText("iCloud")).toBeNull();
});
