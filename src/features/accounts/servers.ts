/** Mail servers in words, and the settings each kind of connection starts from. */
import type {
  CommandError,
  LegacyTls,
  ProbeResult_Serialize,
  Protocol,
  Security,
  Services,
  ServerConfig_Serialize,
  ServerProblem_Serialize,
  TlsReport_Serialize,
  TlsVersion,
} from "@/lib/bindings";

export type Server = ServerConfig_Serialize;
export type Servers = { imap: Server; smtp: Server };
export type TlsReport = TlsReport_Serialize;
export type Probe = ProbeResult_Serialize;
export type Problem = ServerProblem_Serialize;

export const PURPOSE: Record<Protocol, string> = {
  imap: "Ricezione (IMAP)",
  smtp: "Invio (SMTP)",
};

export const SECURITY: Record<Exclude<Security, "plain">, string> = {
  implicit: "SSL/TLS",
  starttls: "STARTTLS",
};

export const VERSION: Record<TlsVersion, string> = {
  tls13: "TLS 1.3",
  tls12: "TLS 1.2",
  tls11: "TLS 1.1",
  tls10: "TLS 1.0",
};

/** The usual port of a protocol with a given security. */
export function usualPort(protocol: Protocol, security: Security): number {
  if (protocol === "imap") return security === "implicit" ? 993 : 143;
  return security === "implicit" ? 465 : 587;
}

/** Changes the security; the port follows, unless the user chose an unusual one. */
export function withSecurity(protocol: Protocol, server: Server, security: Security): Server {
  const usual = server.port === usualPort(protocol, server.security);
  return { ...server, security, port: usual ? usualPort(protocol, security) : server.port };
}

export function emptyServer(protocol: Protocol, username: string): Server {
  return {
    host: "",
    port: usualPort(protocol, "implicit"),
    security: "implicit",
    username,
    auth: "auto",
    legacy: null,
  };
}

/** Apple wants the name alone to read and the whole address to send. */
export function appleServers(email: string): Servers {
  const base = { auth: "auto", legacy: null } as const;
  return {
    imap: {
      ...base,
      host: "imap.mail.me.com",
      port: 993,
      security: "implicit",
      username: email.split("@")[0] ?? email,
    },
    smtp: {
      ...base,
      host: "smtp.mail.me.com",
      port: 587,
      security: "starttls",
      username: email,
    },
  };
}

export const DEFAULT_LEGACY: LegacyTls = {
  minVersion: "tls12",
  secLevel: 1,
  ciphers: "",
  verify: "strict",
};

export const LEGACY_RISK =
  "La modalità legacy usa versioni e cifrari TLS vecchi che un attaccante sulla stessa rete potrebbe riuscire a decifrare o manomettere. Vale solo per questo account; gli altri restano protetti.";

/** Why the modern settings do not work with a server. */
export function weaknessText(probe: Probe): string {
  const { report } = probe;
  switch (probe.weakness) {
    case "weakKeyExchange": {
      const bits = /^DH (\d+)/.exec(report?.keyExchange ?? "")?.[1];
      return `Il server offre solo DHE con chiave a ${bits ?? "pochi"} bit, troppo debole per una connessione moderna.`;
    }
    case "oldVersion":
      return `Il server si ferma a ${report?.protocol.replace(/^TLSv1$/, "TLS 1.0").replace("TLSv", "TLS ") ?? "una versione vecchia di TLS"}, che le connessioni moderne non accettano più.`;
    case "oldCiphers":
      return "Il server offre solo cifrari non più in uso.";
    case "certificate":
      return "Il certificato del server non è affidabile: è scaduto, autofirmato o intestato a un altro nome.";
    default:
      return "Il server non accetta nessuna delle connessioni sicure provate.";
  }
}

export function problemTitle(p: Problem): string {
  const where = p.protocol === "imap" ? "di ricezione" : "di invio";
  switch (p.kind) {
    case "signIn":
      return p.protocol === "imap"
        ? "Nome utente o password non accettati"
        : "La ricezione funziona, ma il server di invio non accetta nome utente o password";
    case "tls":
      return `Il server ${where} non accetta una connessione moderna`;
    case "keyChanged":
      return `Il server ${where} ha cambiato chiave`;
    case "notAllowed":
      return "Il provider non permette l'accesso da un programma di posta";
    case "unreachable":
      return `Il server ${where} non risponde`;
    default:
      return `Il server ${where} ha rifiutato il collegamento`;
  }
}

/** Groups of 4, easier to compare by eye. */
export function fingerprint(hex: string): string {
  return hex.toUpperCase().replace(/(.{4})(?=.)/g, "$1 ");
}

export function commandErrorText(e: unknown): string {
  const message = (e as CommandError | undefined)?.message;
  return typeof message === "string" && message !== ""
    ? message
    : "Il collegamento non è riuscito. Riprova.";
}

/** What to use of a new account. */
export const ALL_SERVICES: Services = { mail: true, calendar: true, contacts: true };
