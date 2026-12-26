/** The parts shared by the wizard and Settings → Account → Connessione. */
import { ShieldAlert, TriangleAlert } from "lucide-react";
import { useId } from "react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import type { LegacyTls, Protocol } from "@/lib/bindings";

import {
  DEFAULT_LEGACY,
  LEGACY_RISK,
  PURPOSE,
  SECURITY,
  VERSION,
  problemTitle,
  weaknessText,
  withSecurity,
  type Problem,
  type Server,
  type TlsReport,
} from "./servers";

function Choice<T extends string>({
  id,
  value,
  options,
  onChange,
}: {
  id: string;
  value: T;
  options: Record<T, string>;
  onChange: (v: T) => void;
}) {
  return (
    <Select value={value} onValueChange={(v) => onChange(v as T)}>
      <SelectTrigger id={id} size="sm" className="w-full">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {(Object.entries(options) as [T, string][]).map(([v, text]) => (
          <SelectItem key={v} value={v}>
            {text}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

function Field({ id, label, children }: { id: string; label: string; children: React.ReactNode }) {
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <Label htmlFor={id} className="text-xs text-muted-foreground">
        {label}
      </Label>
      {children}
    </div>
  );
}

/** Address, port, security and user name of one server. */
export function ServerFields({
  protocol,
  value,
  onChange,
}: {
  protocol: Protocol;
  value: Server;
  onChange: (s: Server) => void;
}) {
  const id = useId();
  return (
    <fieldset className="flex flex-col gap-2.5">
      <legend className="mb-1.5 text-sm font-medium">{PURPOSE[protocol]}</legend>
      <div className="grid grid-cols-[1fr_5rem_7.5rem] gap-2 phone:grid-cols-[5rem_1fr] phone:[&>:first-child]:col-span-2">
        <Field id={`${id}-host`} label="Server">
          <Input
            id={`${id}-host`}
            className="h-8"
            autoComplete="off"
            spellCheck={false}
            placeholder={`${protocol}.esempio.it`}
            value={value.host}
            onChange={(e) => onChange({ ...value, host: e.target.value })}
          />
        </Field>
        <Field id={`${id}-port`} label="Porta">
          <Input
            id={`${id}-port`}
            className="h-8 tabular"
            inputMode="numeric"
            value={value.port || ""}
            onChange={(e) => {
              const port = Number(e.target.value.replace(/\D/g, ""));
              if (port <= 65535) onChange({ ...value, port });
            }}
          />
        </Field>
        <Field id={`${id}-security`} label="Sicurezza">
          <Choice
            id={`${id}-security`}
            value={value.security === "starttls" ? "starttls" : "implicit"}
            options={SECURITY}
            onChange={(security) => onChange(withSecurity(protocol, value, security))}
          />
        </Field>
      </div>
      <Field id={`${id}-user`} label="Nome utente">
        <Input
          id={`${id}-user`}
          className="h-8"
          autoComplete="off"
          spellCheck={false}
          value={value.username}
          onChange={(e) => onChange({ ...value, username: e.target.value })}
        />
      </Field>
    </fieldset>
  );
}

const LEVELS = {
  "2": "2 · attuale",
  "1": "1 · 1024 bit",
  "0": "0 · qualsiasi",
} as const;
const CHECKS = {
  strict: "Completa",
  tofu: "Ricorda la chiave",
  none: "Nessuna (sconsigliato)",
} as const;

/** The legacy mode of one server: off by default, with its risk when on. */
export function LegacyFields({
  value,
  onChange,
}: {
  value: LegacyTls | null;
  onChange: (l: LegacyTls | null) => void;
}) {
  const id = useId();
  return (
    <div className="flex flex-col gap-2.5 rounded-[10px] border px-3 py-2.5">
      <div className="flex items-center justify-between gap-4">
        <Label htmlFor={`${id}-on`} className="text-sm">
          Modalità compatibilità legacy
        </Label>
        <Switch
          id={`${id}-on`}
          checked={value !== null}
          onCheckedChange={(on) => onChange(on ? DEFAULT_LEGACY : null)}
        />
      </div>
      {value && (
        <>
          <p className="flex gap-2 text-xs text-muted-foreground">
            <TriangleAlert className="mt-0.5 size-3.5 shrink-0 text-warning" /> {LEGACY_RISK}
          </p>
          <div className="grid grid-cols-3 gap-2 phone:grid-cols-1">
            <Field id={`${id}-min`} label="Versione minima">
              <Choice
                id={`${id}-min`}
                value={value.minVersion}
                options={VERSION}
                onChange={(minVersion) =>
                  onChange({
                    ...value,
                    minVersion,
                    // TLS 1.0 and 1.1 sign with SHA-1, which OpenSSL accepts at level 0 only.
                    secLevel: minVersion === "tls10" || minVersion === "tls11" ? 0 : value.secLevel,
                  })
                }
              />
            </Field>
            <Field id={`${id}-level`} label="Livello di sicurezza">
              <Choice
                id={`${id}-level`}
                value={String(value.secLevel) as keyof typeof LEVELS}
                options={LEVELS}
                onChange={(l) => onChange({ ...value, secLevel: Number(l) })}
              />
            </Field>
            <Field id={`${id}-verify`} label="Verifica certificato">
              <Choice
                id={`${id}-verify`}
                value={value.verify}
                options={CHECKS}
                onChange={(verify) => onChange({ ...value, verify })}
              />
            </Field>
          </div>
        </>
      )}
    </div>
  );
}

/** What a connection negotiated. */
export function TlsFacts({ report }: { report: TlsReport }) {
  const cert = report.certificates[0];
  const rows: [string, React.ReactNode][] = [
    ["Protocollo", report.protocol],
    ["Cifrario", report.cipher],
    ["Scambio di chiavi", report.keyExchange ?? "—"],
    ["Certificato", report.verified ? "Verificato" : "Non verificato"],
  ];
  if (cert) {
    rows.push(["Intestato a", cert.subject], ["Emesso da", cert.issuer]);
    rows.push(["Scade il", new Date(cert.notAfter).toLocaleDateString("it-IT")]);
    rows.push(["Impronta SHA-256", <span className="break-all">{cert.sha256}</span>]);
  }
  rows.push(["Libreria", report.backend === "openssl" ? "OpenSSL (legacy)" : "rustls (moderna)"]);
  return (
    <dl className="grid grid-cols-[8.5rem_1fr] gap-x-3 gap-y-1 text-xs">
      {rows.map(([k, v]) => (
        <div key={k} className="contents">
          <dt className="text-muted-foreground">{k}</dt>
          <dd className="min-w-0 font-mono [overflow-wrap:anywhere]">{v}</dd>
        </div>
      ))}
    </dl>
  );
}

/** Why the servers cannot be used, and what can be done about it. */
export function ProblemPanel({
  problem,
  busy,
  apple = false,
  onLegacy,
}: {
  problem: Problem;
  busy: boolean;
  apple?: boolean;
  onLegacy: (legacy: LegacyTls) => void;
}) {
  const { probe } = problem;
  const suggested = problem.kind === "tls" ? probe?.suggested : null;
  return (
    <div
      role="alert"
      className="flex flex-col gap-2 rounded-[10px] px-3 py-2.5 text-sm"
      style={{
        background: `color-mix(in oklch, var(${suggested ? "--warning" : "--destructive"}) 11%, transparent)`,
      }}
    >
      <p className="flex gap-2 font-medium">
        <ShieldAlert className="mt-0.5 size-4 shrink-0" strokeWidth={1.75} />
        {problemTitle(problem)}
      </p>
      {suggested && probe ? (
        <>
          <p>{weaknessText(probe)}</p>
          <p className="text-xs text-muted-foreground">{LEGACY_RISK}</p>
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="self-start phone:h-auto phone:min-h-9 phone:self-stretch phone:whitespace-normal"
            disabled={busy}
            onClick={() => onLegacy(suggested)}
          >
            Attiva la modalità legacy per questo account
          </Button>
        </>
      ) : (
        <p className="text-xs text-muted-foreground">
          {problem.kind === "signIn" && apple
            ? "iCloud vuole una password per le app, non quella del tuo Apple ID."
            : probe
              ? weaknessText(probe)
              : problem.message}
        </p>
      )}
    </div>
  );
}
