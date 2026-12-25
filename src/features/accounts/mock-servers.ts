/** Mail servers for the browser preview: one modern, one that needs the legacy mode. */
import type {
  AccountServers_Serialize,
  ConnectOutcome_Serialize,
  Discovered_Serialize,
  MailServerInput_Serialize,
  ProbeResult_Serialize,
  ServerConfig_Serialize,
  TlsReport_Serialize,
} from "@/lib/bindings";
import { mockMail } from "@/features/mail/mock-backend";

import { DEFAULT_LEGACY, appleServers } from "./servers";

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

const report = (legacy: boolean): TlsReport_Serialize => ({
  backend: legacy ? "openssl" : "rustls",
  protocol: legacy ? "TLSv1.2" : "TLSv1.3",
  cipher: legacy ? "DHE-RSA-AES256-GCM-SHA384" : "TLS13_AES_256_GCM_SHA384",
  keyExchange: legacy ? "DH 1024 bit" : "X25519",
  certificates: [
    {
      subject: "CN=*.esempio.it",
      issuer: "C=US, O=Let's Encrypt, CN=R12",
      notAfter: Date.now() + 60 * 86_400_000,
      sha256: "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
    },
  ],
  verified: true,
  spkiSha256: "2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae",
  at: Date.now(),
});

const isOld = (s: ServerConfig_Serialize) => s.host.includes("polito") && s.host.startsWith("imap");

const probe = (s: ServerConfig_Serialize): ProbeResult_Serialize =>
  isOld(s)
    ? {
        attempts: [
          { version: null, secLevel: null, ok: false, error: "handshake failure" },
          { version: "tls13", secLevel: 2, ok: false, error: "protocol version" },
          { version: "tls12", secLevel: 2, ok: false, error: "dh key too small" },
          { version: "tls12", secLevel: 1, ok: true, error: null },
        ],
        modern: false,
        weakness: "weakKeyExchange",
        suggested: DEFAULT_LEGACY,
        report: report(true),
      }
    : {
        attempts: [{ version: null, secLevel: null, ok: true, error: null }],
        modern: true,
        weakness: null,
        suggested: null,
        report: report(false),
      };

function serversOf(domain: string, email: string) {
  const server = (host: string, port: number): ServerConfig_Serialize => ({
    host: `${host}.${domain}`,
    port,
    security: "implicit",
    username: email,
    auth: "auto",
    legacy: null,
  });
  return { imap: server("imap", 993), smtp: server("smtp", 465) };
}

export const mockServers = {
  async discover(address: string): Promise<Discovered_Serialize> {
    await wait(500);
    const domain = address.split("@")[1] ?? "";
    const nothing = { source: "nothing", google: false, apple: false, imap: null, smtp: null };
    if (!domain.includes(".")) throw { kind: "invalid", message: "L'indirizzo non è completo" };
    if (domain === "gmail.com") return { ...nothing, source: "dns", google: true };
    if (domain === "icloud.com")
      return { source: "known", google: false, apple: true, ...appleServers(address) };
    if (domain.startsWith("ignoto")) return { ...nothing, source: "nothing" };
    return { source: "published", google: false, apple: false, ...serversOf(domain, address) };
  },
  async connect(input: MailServerInput_Serialize): Promise<ConnectOutcome_Serialize> {
    await wait(700);
    if (isOld(input.imap) && !input.imap.legacy)
      return {
        account: null,
        problem: {
          protocol: "imap",
          kind: "tls",
          message: "",
          probe: probe(input.imap),
          found: null,
        },
      };
    if (input.imap.host.includes("alice"))
      return {
        account: null,
        problem: {
          protocol: "imap",
          kind: "notAllowed",
          message:
            "TIM permette di leggere questa casella con un programma di posta solo da una rete TIM.",
          probe: null,
          found: null,
        },
      };
    if (input.password === "sbagliata")
      return {
        account: null,
        problem: {
          protocol: "imap",
          kind: "signIn",
          message: "Nome utente o password non accettati dal server",
          probe: null,
          found: null,
        },
      };
    const accounts = await mockMail.listAccounts();
    const account = accounts.find((a) => a.id === input.account) ?? accounts[1]!;
    return { account: { ...account, email: input.email }, problem: null };
  },
  async of(id: number): Promise<AccountServers_Serialize> {
    const account = (await mockMail.listAccounts()).find((a) => a.id === id)!;
    const { imap, smtp } = serversOf(account.email.split("@")[1]!, account.email);
    return {
      imap: {
        config: { ...imap, legacy: account.legacy ? DEFAULT_LEGACY : null },
        report: report(account.legacy),
      },
      smtp: { config: smtp, report: report(false) },
    };
  },
  async probe(server: ServerConfig_Serialize): Promise<ProbeResult_Serialize> {
    await wait(600);
    return probe(server);
  },
};
