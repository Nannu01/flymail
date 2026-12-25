/** The address books, in the sidebar. */
import { BookUser, Users } from "lucide-react";

import { AccountBubble } from "@/components/mail/account-mark";
import { useAccounts } from "@/features/mail/data";
import { cn } from "@/lib/utils";

import { useBooks, useContactsUi } from "./data";

export function ContactsSidebar() {
  const books = useBooks();
  const { accounts } = useAccounts();
  const { book, setBook } = useContactsUi();
  const item = (id: number | null, label: string, icon: React.ReactNode) => (
    <button
      key={id ?? "all"}
      type="button"
      onClick={() => setBook(id)}
      aria-current={book === id ? "page" : undefined}
      className={cn(
        "flex h-8 w-full items-center gap-2.5 rounded-lg px-2 text-left text-sm text-foreground/85 hover:bg-hover",
        book === id && "bg-selection font-medium text-foreground",
      )}
    >
      {icon}
      <span className="min-w-0 truncate">{label}</span>
    </button>
  );
  return (
    <div className="flex flex-col gap-0.5 pt-1">
      {item(
        null,
        "Tutti i contatti",
        <Users
          className={cn("size-4", book === null ? "text-primary" : "text-muted-foreground")}
          strokeWidth={1.75}
        />,
      )}
      {accounts.flatMap((a) =>
        books
          .filter((b) => b.accountId === a.id)
          .map((b, _, mine) =>
            item(
              b.id,
              mine.length > 1 ? `${a.label} · ${b.name}` : a.label,
              <AccountBubble account={a} size={18} />,
            ),
          ),
      )}
      {books.length === 0 && (
        <p className="flex gap-2 px-2 pt-2 text-xs text-muted-foreground">
          <BookUser className="size-4 shrink-0" />
          Le rubriche degli account Google e iCloud compariranno qui.
        </p>
      )}
    </div>
  );
}
