import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";

import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";

import { MailConnect } from "./mail-connect";

function show(props: Partial<React.ComponentProps<typeof MailConnect>> = {}) {
  const onConnected = vi.fn();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Dialog open>
        <DialogContent aria-describedby={undefined}>
          <DialogTitle>Prova</DialogTitle>
          <MailConnect kind="imap" color="palette:blue" onConnected={onConnected} {...props} />
        </DialogContent>
      </Dialog>
    </QueryClientProvider>,
  );
  return onConnected;
}

const type = (label: string, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } });

describe("MailConnect", () => {
  it("asks for the password only after showing the servers", async () => {
    const connected = show();
    type("Indirizzo email", "s1@studenti.polito.it");
    expect(screen.queryByLabelText("Password")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Continua" }));
    await screen.findByText("imap.studenti.polito.it · smtp.studenti.polito.it");
    type("Password", "x");
    fireEvent.click(screen.getByRole("button", { name: "Collega" }));
    await screen.findByText(/solo DHE con chiave a 1024 bit/, {}, { timeout: 3000 });
    expect(connected).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: /Attiva la modalità legacy/ }));
    await waitFor(() => expect(connected).toHaveBeenCalled(), { timeout: 3000 });
  });

  it("sends Google mailboxes to Google", async () => {
    const onGoogle = vi.fn();
    show({ onGoogle });
    type("Indirizzo email", "anna@gmail.com");
    fireEvent.click(screen.getByRole("button", { name: "Continua" }));
    fireEvent.click(await screen.findByRole("button", { name: "Usa Google" }, { timeout: 3000 }));
    expect(onGoogle).toHaveBeenCalled();
    expect(screen.queryByLabelText("Password")).toBeNull();
  });

  it("explains which password iCloud wants", async () => {
    show({ kind: "icloud" });
    type("Indirizzo email", "mario@icloud.com");
    type("Password per l'app", "sbagliata");
    fireEvent.click(screen.getByRole("button", { name: "Collega" }));
    await screen.findByText(/non quella del tuo Apple ID/, {}, { timeout: 3000 });
  });
});
