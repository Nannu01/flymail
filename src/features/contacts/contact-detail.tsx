/** Everything known about a person, from every address book. */
import { useQueryClient } from "@tanstack/react-query";
import { CalendarPlus, Mail, MessagesSquare, Pencil, Trash2 } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { AccountBadge } from "@/components/mail/account-mark";
import { SenderAvatar } from "@/components/mail/sender-avatar";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { newEventAt } from "@/features/calendar/navigate";
import { useCalendar } from "@/features/calendar/store";
import { startCompose } from "@/features/compose/store";
import { useAccounts } from "@/features/mail/data";
import { useMail } from "@/features/mail/store";
import type { CommandError } from "@/lib/bindings";
import { isPhone } from "@/lib/platform";
import { useSettings } from "@/lib/settings";
import { api, openExternal } from "@/lib/tauri";

import { invalidateContacts, showMessagesOf, useBooks, useContactsUi } from "./data";
import { birthdayText, labelText, type Contact, type PersonCard } from "./people";
import { pictureOf } from "./picture";

const isWeb = (s: string) => /^https?:\/\//i.test(s);

export function ContactDetail({ person }: { person: PersonCard }) {
  const { calendar: prefs } = useSettings();
  const { accounts } = useAccounts();
  const books = useBooks();
  const edit = useContactsUi((s) => s.edit);
  const [removing, setRemoving] = useState<Contact | null>(null);
  const first = person.cards[0]!.fields;
  const work = [first.jobTitle, first.organization].filter(Boolean).join(" · ");
  const email = person.emails[0]?.value;
  const one = <K extends "addresses">(k: K) => person.cards.flatMap((c) => c.fields[k]);
  const values = (k: "nickname" | "birthday" | "notes") => [
    ...new Set(person.cards.map((c) => c.fields[k]).filter(Boolean)),
  ];

  return (
    <div className="h-full overflow-y-auto select-text">
      <header
        data-tauri-drag-region
        className="flex flex-col items-center gap-3 px-8 pt-10 pb-6 phone:px-4 phone:pt-6 text-center"
      >
        <SenderAvatar
          person={{ name: person.name, email: email ?? person.name }}
          picture={pictureOf(person)}
          size={88}
        />
        <div>
          <h2 className="font-display text-2xl font-semibold tracking-tight">{person.name}</h2>
          {work && <p className="text-sm text-muted-foreground">{work}</p>}
        </div>
        <div className="flex flex-wrap justify-center gap-2">
          <Button
            size="sm"
            disabled={!email}
            onClick={() => void startCompose({ to: [{ name: person.name, email: email! }] })}
          >
            <Mail /> Scrivi
          </Button>
          <Button
            size="sm"
            variant="outline"
            disabled={!email}
            onClick={() => showMessagesOf(email!)}
          >
            <MessagesSquare /> Vedi messaggi
          </Button>
          <Button
            size="sm"
            variant="outline"
            disabled={!email}
            onClick={() => {
              const { day, startNew } = useCalendar.getState();
              useMail.getState().setSection("calendar");
              startNew({
                ...newEventAt(day, prefs),
                attendees: [
                  { name: person.name, email: email!, answer: "needsAction", optional: false },
                ],
              });
            }}
          >
            <CalendarPlus /> Invita
          </Button>
        </div>
      </header>
      <div className="mx-auto flex max-w-xl flex-col gap-1 px-8 pb-8 phone:px-4">
        {person.emails.map((e) => (
          <Entry key={e.value} label={labelText(e.label)}>
            <button
              type="button"
              className="text-left text-primary select-text hover:underline"
              onClick={() => void startCompose({ to: [{ name: person.name, email: e.value }] })}
            >
              {e.value}
            </button>
          </Entry>
        ))}
        {person.phones.map((p) => (
          <Entry key={p.value} label={labelText(p.label)}>
            {isPhone ? (
              <button
                type="button"
                className="text-left text-primary tabular"
                onClick={() => openExternal(`tel:${p.value.replace(/[^\d+*#,;]/g, "")}`)}
              >
                {p.value}
              </button>
            ) : (
              <span className="tabular">{p.value}</span>
            )}
          </Entry>
        ))}
        {one("addresses").map((a) => (
          <Entry key={a.value} label={labelText(a.label)}>
            <span className="whitespace-pre-line">{a.value}</span>
          </Entry>
        ))}
        {values("nickname").map((v) => (
          <Entry key={v} label="Soprannome">
            {v}
          </Entry>
        ))}
        {values("birthday").map((v) => (
          <Entry key={v} label="Compleanno">
            {birthdayText(v)}
          </Entry>
        ))}
        {values("notes").map((v) => (
          <Entry key={v} label="Note">
            {isWeb(v) ? (
              <button type="button" className="text-primary" onClick={() => openExternal(v)}>
                {v}
              </button>
            ) : (
              <span className="whitespace-pre-wrap">{v}</span>
            )}
          </Entry>
        ))}
        <h3 className="mt-6 mb-1 text-xs font-medium text-muted-foreground">
          {person.cards.length > 1 ? "Presente in più rubriche" : "Rubrica"}
        </h3>
        {person.cards.map((c) => {
          const book = books.find((b) => b.id === c.bookId);
          const account = accounts.find((a) => a.id === c.accountId);
          return (
            <div key={c.id} className="flex items-center gap-2 rounded-lg border px-3 py-2">
              {account && <AccountBadge account={account} />}
              <span className="min-w-0 flex-1 truncate text-sm text-muted-foreground">
                {book?.name}
                {book?.readOnly && " · sola lettura"}
              </span>
              {!book?.readOnly && (
                <>
                  <Button variant="ghost" size="sm" onClick={() => edit({ id: c.id })}>
                    <Pencil /> Modifica
                  </Button>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label="Elimina contatto"
                    className="text-muted-foreground hover:text-destructive"
                    onClick={() => setRemoving(c)}
                  >
                    <Trash2 />
                  </Button>
                </>
              )}
            </div>
          );
        })}
      </div>
      <Remove contact={removing} close={() => setRemoving(null)} />
    </div>
  );
}

function Entry({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="grid grid-cols-[7rem_1fr] gap-3 phone:grid-cols-[5rem_1fr] border-b py-2.5 text-sm last:border-b-0">
      <span className="truncate text-muted-foreground">{label}</span>
      <span className="min-w-0 break-words phone:wrap-anywhere">{children}</span>
    </div>
  );
}

function Remove({ contact, close }: { contact: Contact | null; close: () => void }) {
  const client = useQueryClient();
  return (
    <AlertDialog open={contact !== null} onOpenChange={(o) => !o && close()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>Eliminare {contact?.displayName}?</AlertDialogTitle>
          <AlertDialogDescription>
            Il contatto sparirà anche dalla rubrica dell'account e dagli altri dispositivi.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Annulla</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            onClick={async () => {
              if (!contact) return;
              try {
                await api.contacts.remove(contact.id);
                toast.success("Contatto eliminato", { duration: 2500 });
              } catch (e) {
                toast.error("Non è stato possibile eliminare il contatto", {
                  description: (e as CommandError | undefined)?.message,
                });
              }
              invalidateContacts(client);
              close();
            }}
          >
            Elimina
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
