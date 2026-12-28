import { CheckCircle2, Download, ExternalLink, KeyRound, Loader2, RefreshCw } from "lucide-react";
import { useState } from "react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Notes, ReleaseNotes } from "@/features/settings/release-notes";
import { Row } from "@/features/settings/row";
import { isPhone } from "@/lib/platform";
import type { InstallProgress_Serialize } from "@/lib/bindings";
import { formatSize } from "@/lib/attachments";
import { parseGroups } from "@/lib/release-notes";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import { api, openExternal } from "@/lib/tauri";
import { cn } from "@/lib/utils";
import {
  daysUntilExpiry,
  EXPIRY_WARNING_DAYS,
  parseTokenExpiry,
  updateErrorText,
  useRemoveToken,
  useSaveToken,
  useUpdateCheck,
  useUpdateInfo,
} from "@/lib/updates";

const TOKEN_HELP = "https://github.com/settings/personal-access-tokens/new";

const dateFormat = new Intl.DateTimeFormat("it-IT", {
  day: "numeric",
  month: "long",
  year: "numeric",
});

function formatDate(value: string | null | undefined): string | null {
  const date = parseTokenExpiry(value);
  return date ? dateFormat.format(date) : null;
}

export function UpdatesSection() {
  const info = useUpdateInfo();
  const { updates } = useSettings();
  const { setUpdates } = useUpdateSettings();

  return (
    <div className="flex flex-col">
      <Row
        label="Versione installata"
        hint={info.data ? `Repository ${info.data.repository}` : undefined}
      >
        <span className="font-mono text-sm tabular">{info.data?.currentVersion ?? "…"}</span>
      </Row>
      <CheckRow tokenSaved={info.data?.tokenSaved === true} />
      <Row
        label="Controlla automaticamente"
        hint="All'avvio e ogni 24 ore. Ti avvisa soltanto: l'installazione parte solo quando lo chiedi tu."
        htmlFor="auto-check"
      >
        <Switch
          id="auto-check"
          checked={updates.autoCheck}
          onCheckedChange={(autoCheck) => setUpdates({ autoCheck })}
        />
      </Row>
      <ReleaseNotes current={info.data?.currentVersion} />
      <TokenBlock
        saved={info.data?.tokenSaved === true}
        expires={formatDate(info.data?.tokenExpires)}
        expiringSoon={(daysUntilExpiry(info.data?.tokenExpires) ?? Infinity) <= EXPIRY_WARNING_DAYS}
      />
      <p className="mt-5 text-xs leading-5 text-muted-foreground">
        Gli aggiornamenti sostituiscono solo l'app: database, impostazioni e account restano dove
        sono. Ogni pacchetto è firmato e viene verificato prima dell'installazione; se lo schema del
        database cambia, Flymail ne fa prima una copia di sicurezza.
      </p>
    </div>
  );
}

function CheckRow({ tokenSaved }: { tokenSaved: boolean }) {
  const check = useUpdateCheck();
  const [progress, setProgress] = useState<{ done: number; total: number | null } | null>(null);
  const [installing, setInstalling] = useState(false);
  const [installError, setInstallError] = useState<unknown>(null);

  const install = async () => {
    setInstallError(null);
    setProgress({ done: 0, total: null });
    try {
      await api.updates.install((event: InstallProgress_Serialize) => {
        if (event.event === "started") setProgress({ done: 0, total: event.totalBytes });
        else if (event.event === "progress")
          setProgress((p) => ({ done: event.downloadedBytes, total: p?.total ?? null }));
        else setInstalling(true);
      });
      // On success the app restarts; nothing else to do here.
    } catch (e) {
      setInstallError(e);
      setProgress(null);
      setInstalling(false);
    }
  };

  const result = check.data;
  const busy = check.isFetching || progress !== null;
  const notes = result?.status === "available" ? (result.notes ?? "") : "";
  const groups = parseGroups(notes);

  return (
    <div className="border-b py-3.5">
      <div className="flex items-center justify-between gap-6 phone:flex-wrap phone:gap-y-2.5">
        <div className="min-w-0 text-sm">
          {!result && !check.error && <span className="font-medium">Aggiornamenti</span>}
          {result?.status === "upToDate" && (
            <span className="flex items-center gap-1.5 font-medium">
              <CheckCircle2 className="size-4 text-success" /> Flymail è aggiornato
            </span>
          )}
          {result?.status === "available" && (
            <span className="font-medium">
              Disponibile Flymail {result.version}
              {formatDate(result.publishedAt) && (
                <span className="font-normal text-muted-foreground">
                  {" "}
                  · {formatDate(result.publishedAt)}
                </span>
              )}
            </span>
          )}
          {check.error && !result && <span className="font-medium">Controllo non riuscito</span>}
        </div>
        <div className="flex shrink-0 flex-wrap gap-2 phone:shrink">
          <Button
            variant="outline"
            size="sm"
            disabled={!tokenSaved || busy}
            onClick={() => void check.refetch()}
          >
            {check.isFetching ? <Loader2 className="animate-spin" /> : <RefreshCw />}
            Cerca aggiornamenti
          </Button>
          {result?.status === "available" && (
            <Button size="sm" disabled={busy} onClick={() => void install()}>
              <Download /> Installa e riavvia
            </Button>
          )}
        </div>
      </div>

      {!tokenSaved && (
        <p className="mt-1 text-xs text-muted-foreground">
          Aggiungi un token GitHub qui sotto per controllare le nuove versioni.
        </p>
      )}
      {check.error && (
        <p className="mt-2 text-xs text-destructive">{updateErrorText(check.error)}</p>
      )}
      {installError !== null && (
        <p className="mt-2 text-xs text-destructive">{updateErrorText(installError)}</p>
      )}

      {/* Read as text, never as HTML: they come from the network. */}
      {notes &&
        (groups.length > 0 ? (
          <div className="mt-3 max-h-80 overflow-y-auto rounded-lg border px-4 py-3">
            <Notes groups={groups} />
          </div>
        ) : (
          <div className="mt-3 max-h-40 overflow-y-auto rounded-lg bg-muted px-3 py-2 text-xs leading-5 whitespace-pre-wrap text-foreground/85">
            {notes}
          </div>
        ))}

      {progress && (
        <div className="mt-3" aria-live="polite">
          <div className="h-1.5 overflow-hidden rounded-full bg-muted">
            <div
              className="h-full rounded-full bg-primary transition-[width]"
              style={{
                width: progress.total
                  ? `${Math.min(100, (progress.done / progress.total) * 100)}%`
                  : "30%",
              }}
            />
          </div>
          <p className="mt-1.5 text-xs text-muted-foreground tabular">
            {installing
              ? "Verifica della firma e installazione… Flymail si riavvierà da sola."
              : `Download ${formatSize(progress.done)}${progress.total ? ` di ${formatSize(progress.total)}` : ""}`}
          </p>
        </div>
      )}
    </div>
  );
}

function TokenBlock({
  saved,
  expires,
  expiringSoon,
}: {
  saved: boolean;
  expires: string | null;
  expiringSoon: boolean;
}) {
  const [editing, setEditing] = useState(false);
  const [value, setValue] = useState("");
  const save = useSaveToken();
  const remove = useRemoveToken();
  const showForm = !saved || editing;

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    save.mutate(value, {
      onSuccess: () => {
        setValue("");
        setEditing(false);
      },
    });
  };

  return (
    <div className="border-b py-3.5">
      <div className="flex items-center justify-between gap-6 phone:flex-wrap phone:gap-y-2.5">
        <div className="min-w-0">
          <div className="flex items-center gap-1.5 text-sm font-medium">
            <KeyRound className="size-4 text-muted-foreground" /> Token GitHub
          </div>
          <p
            className={cn(
              "mt-0.5 text-xs text-muted-foreground",
              saved && expiringSoon && "font-medium text-destructive",
            )}
          >
            {saved
              ? `Salvato ${isPhone ? "cifrato sul telefono" : "nel portachiavi"}${expires ? `, scade il ${expires}` : ""}. Non viene mai mostrato.`
              : "Il repository è privato: serve un token di sola lettura per scaricare le versioni."}
          </p>
        </div>
        {saved && !editing && (
          <div className="flex shrink-0 gap-2">
            <Button variant="outline" size="sm" onClick={() => setEditing(true)}>
              Sostituisci
            </Button>
            <Button
              variant="ghost"
              size="sm"
              className="text-destructive"
              disabled={remove.isPending}
              onClick={() => remove.mutate()}
            >
              Rimuovi
            </Button>
          </div>
        )}
      </div>

      {showForm && (
        <form onSubmit={submit} className="mt-3 flex flex-col gap-2">
          <div className="flex gap-2 phone:flex-wrap">
            <Input
              type="password"
              autoComplete="off"
              spellCheck={false}
              placeholder="github_pat_…"
              aria-label="Token GitHub"
              value={value}
              onChange={(e) => setValue(e.target.value)}
              className="font-mono"
            />
            <Button type="submit" disabled={value.trim() === "" || save.isPending}>
              {save.isPending && <Loader2 className="animate-spin" />}
              Verifica e salva
            </Button>
            {editing && (
              <Button type="button" variant="ghost" onClick={() => setEditing(false)}>
                Annulla
              </Button>
            )}
          </div>
          {save.error && <p className="text-xs text-destructive">{updateErrorText(save.error)}</p>}
          <p className="text-xs leading-5 text-muted-foreground">
            Crealo su GitHub come <em>fine-grained token</em>: accesso al solo repository di
            Flymail, permesso <strong>Contents: Read-only</strong>, nient'altro.{" "}
            <button
              type="button"
              onClick={() => openExternal(TOKEN_HELP)}
              className="inline-flex items-center gap-0.5 text-primary underline-offset-2 hover:underline"
            >
              Crea il token <ExternalLink className="size-3" />
            </button>
          </p>
        </form>
      )}
    </div>
  );
}
