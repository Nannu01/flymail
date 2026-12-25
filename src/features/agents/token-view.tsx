/** A token just made, with what to paste in the clients. It is never shown again. */
import { Check, Copy, KeyRound } from "lucide-react";
import { useState } from "react";

import { Button } from "@/components/ui/button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { useSettings } from "@/lib/settings";

import { useServer } from "./data";
import { snippets } from "./snippets";

function CopyButton({ text, label }: { text: string; label: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <Button
      variant="outline"
      size="sm"
      onClick={() =>
        void navigator.clipboard.writeText(text).then(() => {
          setCopied(true);
          setTimeout(() => setCopied(false), 2000);
        })
      }
    >
      {copied ? <Check /> : <Copy />} {copied ? "Copiato" : label}
    </Button>
  );
}

export function TokenView({
  name,
  token,
  onDone,
}: {
  name: string;
  token: string;
  onDone: () => void;
}) {
  const { agents } = useSettings();
  const server = useServer();
  const all = snippets(token, server?.sidecar ?? "flymail-mcp", agents.port);
  return (
    <div className="space-y-5">
      <div className="flex gap-3 rounded-xl border border-primary/30 bg-primary/5 p-4">
        <KeyRound className="mt-0.5 size-4 shrink-0 text-primary" />
        <div className="min-w-0 flex-1 text-sm">
          <p className="font-medium">Il token di «{name}»</p>
          <p className="mt-0.5 text-muted-foreground">
            Copialo adesso: Flymail ne conserva solo un'impronta e non potrà mostrarlo di nuovo. Chi
            lo ha può fare quello che il profilo permette.
          </p>
          <code className="mt-3 block rounded-lg bg-muted px-3 py-2 font-mono text-xs break-all select-all">
            {token}
          </code>
          <div className="mt-3">
            <CopyButton text={token} label="Copia il token" />
          </div>
        </div>
      </div>

      <div>
        <p className="mb-2 text-sm font-medium">Collega il tuo agente</p>
        <Tabs defaultValue="desktop">
          <TabsList>
            {all.map((s) => (
              <TabsTrigger key={s.id} value={s.id} className="px-3">
                {s.label}
              </TabsTrigger>
            ))}
          </TabsList>
          {all.map((s) => (
            <TabsContent key={s.id} value={s.id} className="space-y-3 pt-1">
              <p className="text-xs leading-5 text-muted-foreground">{s.hint}</p>
              <pre className="max-h-56 overflow-auto rounded-xl border bg-canvas/50 p-3 font-mono text-xs leading-5 break-all whitespace-pre-wrap select-text">
                {s.text}
              </pre>
              <CopyButton text={s.text} label="Copia" />
            </TabsContent>
          ))}
        </Tabs>
      </div>
      <Button onClick={onDone}>Ho finito</Button>
    </div>
  );
}
