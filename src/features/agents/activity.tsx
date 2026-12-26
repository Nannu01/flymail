/** What the agents did (docs/UI_SPEC.md §13, "Agenti → Attività"). */
import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import { Bot, ChevronRight, ListFilter, PencilLine, Undo2 } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { invalidateMail, useAccounts } from "@/features/mail/data";
import type { AgentCall_Serialize } from "@/lib/bindings";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { agentKeys, useProfiles } from "./data";
import { OUTCOMES } from "./levels";

const ALL = "all";
const PAGE = 100;

const when = new Intl.DateTimeFormat("it-IT", {
  day: "numeric",
  month: "short",
  hour: "2-digit",
  minute: "2-digit",
});

export function Activity() {
  const profiles = useProfiles().data ?? [];
  const [profile, setProfile] = useState(ALL);
  const [outcome, setOutcome] = useState(ALL);
  const [changesOnly, setChangesOnly] = useState(false);
  const query = useInfiniteQuery({
    queryKey: [...agentKeys.activity, { profile, outcome, changesOnly }],
    queryFn: ({ pageParam }) =>
      api.agents.activity({
        profile: profile === ALL ? null : Number(profile),
        outcome: outcome === ALL ? null : outcome,
        changesOnly,
        before: pageParam,
      }),
    initialPageParam: null as number | null,
    getNextPageParam: (last) => (last.length < PAGE ? undefined : last.at(-1)!.id),
  });
  const calls = query.data?.pages.flat() ?? [];

  return (
    <div>
      <div className="mb-3 flex flex-wrap items-center gap-2">
        <Select value={profile} onValueChange={setProfile}>
          <SelectTrigger size="sm" className="w-44" aria-label="Profilo">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={ALL}>
              <Bot /> Tutti i profili
            </SelectItem>
            {profiles.map((p) => (
              <SelectItem key={p.id} value={String(p.id)}>
                <Bot /> {p.settings.name}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Select value={outcome} onValueChange={setOutcome}>
          <SelectTrigger size="sm" className="w-40" aria-label="Esito">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={ALL}>
              <ListFilter /> Ogni esito
            </SelectItem>
            {Object.entries(OUTCOMES).map(([id, o]) => (
              <SelectItem key={id} value={id}>
                <o.icon style={{ color: o.tone }} /> {o.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Label htmlFor="changes-only" className="ml-auto text-xs font-normal">
          <PencilLine className="size-3.5 text-muted-foreground" /> Solo le modifiche
          <Switch id="changes-only" checked={changesOnly} onCheckedChange={setChangesOnly} />
        </Label>
      </div>
      {calls.length === 0 ? (
        <p className="rounded-xl border border-dashed py-10 text-center text-sm text-muted-foreground">
          {query.isLoading ? "Un momento…" : "Nessuna attività. Qui vedrai tutto quello che fanno."}
        </p>
      ) : (
        <ul className="divide-y rounded-xl border">
          {calls.map((c) => (
            <Line key={c.id} call={c} />
          ))}
        </ul>
      )}
      {query.hasNextPage && (
        <Button
          variant="ghost"
          size="sm"
          className="mt-2 w-full"
          disabled={query.isFetchingNextPage}
          onClick={() => void query.fetchNextPage()}
        >
          Mostra i precedenti
        </Button>
      )}
    </div>
  );
}

function pretty(args: string): string {
  try {
    return JSON.stringify(JSON.parse(args), null, 2);
  } catch {
    return args;
  }
}

function Line({ call }: { call: AgentCall_Serialize }) {
  const client = useQueryClient();
  const [open, setOpen] = useState(false);
  const { accounts } = useAccounts();
  const account = accounts.find((a) => a.id === call.accountId);
  const outcome = OUTCOMES[call.outcome];
  const Icon = outcome?.icon ?? Bot;
  const undo = () =>
    void api.agents
      .undo(call.id)
      .then((done) => {
        if (done) toast.success("Annullato");
        else toast.error("Non si può più annullare");
        invalidateMail(client);
        void client.invalidateQueries({ queryKey: agentKeys.activity });
      })
      .catch(() => toast.error("Non sono riuscito ad annullare"));
  return (
    <li>
      <div className="flex items-center gap-3 px-3 py-2 text-sm">
        <button
          onClick={() => setOpen(!open)}
          aria-expanded={open}
          className="flex min-w-0 flex-1 items-center gap-2.5 text-left"
        >
          <ChevronRight
            className={cn(
              "size-3.5 shrink-0 text-muted-foreground transition-transform",
              open && "rotate-90",
            )}
          />
          <Icon className="size-3.5 shrink-0" style={{ color: outcome?.tone }} strokeWidth={2} />
          <span className="min-w-0 truncate">
            {call.title}
            <span className="text-muted-foreground">
              {" · "}
              {call.profile}
              {account && ` · ${account.label}`}
            </span>
          </span>
        </button>
        {!["ok", "approved"].includes(call.outcome) && (
          <span className="shrink-0 text-xs" style={{ color: outcome?.tone }}>
            {outcome?.label ?? call.outcome}
          </span>
        )}
        {call.undone && <span className="shrink-0 text-xs text-muted-foreground">Annullato</span>}
        {call.undoable && (
          <Button variant="ghost" size="sm" className="h-7 px-2 text-xs" onClick={undo}>
            <Undo2 className="size-3.5" /> Annulla
          </Button>
        )}
        <time className="shrink-0 text-xs text-muted-foreground tabular">
          {when.format(call.at)}
        </time>
      </div>
      {open && (
        <div className="space-y-2 px-3 pb-3 pl-9 text-xs">
          <p className="text-muted-foreground">
            <span className="font-mono">{call.tool}</span>
            {call.client && ` · ${call.client}`} · {call.transport}
            {call.durationMs !== null && ` · ${call.durationMs.toLocaleString("it-IT")} ms`}
          </p>
          {call.error && <p>{call.error}</p>}
          <pre className="max-h-48 overflow-auto rounded-lg bg-muted px-3 py-2 font-mono leading-5 break-all whitespace-pre-wrap select-text">
            {pretty(call.args)}
          </pre>
        </div>
      )}
    </li>
  );
}
