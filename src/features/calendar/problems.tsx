import { KeyRound } from "lucide-react";

import { Button } from "@/components/ui/button";
import { useAccounts } from "@/features/mail/data";
import { useMail } from "@/features/mail/store";

import { PROBLEM_TEXT, usePimStatus } from "./data";

/** Accounts whose calendars or contacts are not up to date, and what to do about it. */
export function Problems({ what }: { what: "calendars" | "contacts" }) {
  const status = usePimStatus();
  const { accounts } = useAccounts();
  const openWizard = useMail((s) => s.openWizard);
  const name = what === "calendars" ? "la Google Calendar API" : "la People API";
  return status.map((s) => {
    const problem = s[what];
    const account = accounts.find((a) => a.id === s.accountId);
    if (!problem || problem === "offline" || !account) return null;
    return (
      <div
        key={s.accountId}
        role="status"
        className="mx-4 mb-3 flex shrink-0 items-center gap-3 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-xs"
      >
        <KeyRound className="size-4 shrink-0 text-warning" />
        <span className="min-w-0 flex-1">
          <span className="font-medium">{account.label}</span>: {PROBLEM_TEXT[problem](name)}
        </span>
        {(problem === "missingScope" || problem === "auth") && (
          <Button size="sm" variant="outline" onClick={() => openWizard(account.id)}>
            Ricollega
          </Button>
        )}
      </div>
    );
  });
}
