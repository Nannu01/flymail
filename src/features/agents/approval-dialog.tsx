/** An agent waits for the user's answer (docs/SECURITY.md §5.4). */
import { useQueryClient } from "@tanstack/react-query";
import { Bot, Check, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";

import {
  AlertDialog,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import type { Approval_Serialize } from "@/lib/bindings";
import { api } from "@/lib/tauri";

import { agentKeys, useAgentsUi, useApprovals } from "./data";

/** A window that appears while typing must not take that key for an answer. */
const GRACE = 600;

export function ApprovalDialog() {
  const waiting = useApprovals();
  const aside = useAgentsUi((s) => s.aside);
  const setAside = useAgentsUi((s) => s.setAside);
  const current = waiting.find((a) => !aside.includes(a.id));

  return (
    <AlertDialog
      open={current !== undefined}
      onOpenChange={(open) => !open && setAside(waiting.map((a) => a.id))}
    >
      {current && (
        <Request
          key={current.id}
          request={current}
          others={waiting.filter((a) => !aside.includes(a.id)).length - 1}
        />
      )}
    </AlertDialog>
  );
}

function Request({ request, others }: { request: Approval_Serialize; others: number }) {
  const client = useQueryClient();
  const box = useRef<HTMLDivElement>(null);
  const [ready, setReady] = useState(false);
  const [busy, setBusy] = useState(false);
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    const grace = setTimeout(() => setReady(true), GRACE);
    const clock = setInterval(() => setNow(Date.now()), 1000);
    return () => {
      clearTimeout(grace);
      clearInterval(clock);
    };
  }, []);

  const left = Math.max(0, request.expiresAt - now);
  const whole = Math.max(1, request.expiresAt - request.createdAt);
  const seconds = Math.ceil(left / 1000);
  const { facts, text, items } = request.details;

  const decide = (approved: boolean) => {
    setBusy(true);
    void api.agents
      .decide(request.id, approved)
      .then((told) => {
        if (!told) toast.info("La richiesta era già scaduta: non è stato fatto nulla");
      })
      .catch(() => toast.error("Non sono riuscito a rispondere all'agente"))
      .finally(() => {
        setBusy(false);
        void client.invalidateQueries({ queryKey: agentKeys.approvals });
      });
  };

  return (
    <AlertDialogContent
      ref={box}
      tabIndex={-1}
      onOpenAutoFocus={(e) => {
        e.preventDefault();
        box.current?.focus();
      }}
      className="flex max-h-[min(680px,88vh)] flex-col gap-0 overflow-hidden rounded-island p-0 outline-none sm:max-w-xl"
    >
      <div className="flex items-start gap-3.5 px-6 pt-6 pb-4">
        <span className="flex size-10 shrink-0 items-center justify-center rounded-xl bg-primary/10 text-primary">
          <Bot className="size-5" strokeWidth={1.75} />
        </span>
        <div className="min-w-0">
          <AlertDialogDescription className="text-sm">
            <span className="font-medium text-foreground">{request.profile}</span> chiede la tua
            approvazione
          </AlertDialogDescription>
          <AlertDialogTitle className="mt-0.5 font-display text-lg leading-snug font-semibold text-balance break-words">
            {request.summary}
          </AlertDialogTitle>
        </div>
      </div>

      <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-6 pb-5">
        {facts.length > 0 && (
          <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1.5 text-sm">
            {facts.map((f) => (
              <div key={f.label} className="contents">
                <dt className="text-muted-foreground">{f.label}</dt>
                <dd className="break-words">{f.value}</dd>
              </div>
            ))}
          </dl>
        )}
        {text && (
          <div className="rounded-xl border bg-canvas/50 px-4 py-3 text-sm leading-6 break-words whitespace-pre-wrap">
            {text}
          </div>
        )}
        {items.length > 0 && (
          <ul className="divide-y rounded-xl border text-sm">
            {items.map((item, i) => (
              <li key={i} className="truncate px-4 py-2" title={item}>
                {item}
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="border-t">
        <div className="h-0.5 bg-border">
          <div
            className="h-full bg-primary transition-[width] duration-1000 ease-linear"
            style={{ width: `${Math.min(100, (left / whole) * 100)}%` }}
          />
        </div>
        <div className="flex items-center gap-2 px-6 py-4">
          <p className="min-w-0 flex-1 text-xs text-muted-foreground tabular">
            {seconds > 0
              ? `Scade tra ${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`
              : "Scaduta"}
            {others > 0 &&
              (others === 1 ? " · un'altra in attesa" : ` · altre ${others} in attesa`)}
          </p>
          <Button variant="outline" disabled={!ready || busy} onClick={() => decide(false)}>
            <X /> Rifiuta
          </Button>
          <Button disabled={!ready || busy || left === 0} onClick={() => decide(true)}>
            <Check /> Approva
          </Button>
        </div>
      </div>
    </AlertDialogContent>
  );
}
