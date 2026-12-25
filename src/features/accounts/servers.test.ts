import { mockServers } from "./mock-servers";
import {
  appleServers,
  emptyServer,
  fingerprint,
  problemTitle,
  type Problem,
  weaknessText,
  withSecurity,
} from "./servers";

describe("mail servers", () => {
  it("knows how Apple names its users", () => {
    const { imap, smtp } = appleServers("mario@icloud.com");
    expect(imap.username).toBe("mario");
    expect(smtp.username).toBe("mario@icloud.com");
    expect(smtp.security).toBe("starttls");
  });

  it("moves the port with the security, unless it is an unusual one", () => {
    const server = emptyServer("imap", "a@b.it");
    expect(withSecurity("imap", server, "starttls").port).toBe(143);
    expect(withSecurity("smtp", emptyServer("smtp", ""), "starttls").port).toBe(587);
    expect(withSecurity("imap", { ...server, port: 9993 }, "starttls").port).toBe(9993);
  });

  it("explains a weak key exchange and proposes the legacy mode", async () => {
    const found = await mockServers.discover("s1@studenti.polito.it");
    const { problem } = await mockServers.connect({
      account: null,
      email: "s1@studenti.polito.it",
      displayName: "",
      label: "",
      color: "palette:blue",
      imap: found.imap!,
      smtp: found.smtp!,
      password: "x",
      smtpPassword: null,
      services: null,
    });
    expect(problemTitle(problem!)).toContain("ricezione");
    expect(weaknessText(problem!.probe!)).toContain("solo DHE con chiave a 1024 bit");
    expect(problem!.probe!.suggested?.verify).toBe("strict");
  });

  it("says when the provider keeps mail programs out", () => {
    const text = problemTitle({ protocol: "imap", kind: "notAllowed" } as Problem);
    expect(text).toContain("non permette");
  });

  it("names the old versions of TLS", () => {
    const probe = {
      attempts: [],
      modern: false,
      weakness: "oldVersion" as const,
      suggested: null,
      report: {
        backend: "openssl",
        protocol: "TLSv1",
        cipher: "",
        keyExchange: null,
        certificates: [],
        verified: false,
        spkiSha256: null,
        at: 0,
      },
    };
    expect(weaknessText(probe)).toContain("si ferma a TLS 1.0,");
  });

  it("groups fingerprints", () => {
    expect(fingerprint("abcdef0123")).toBe("ABCD EF01 23");
  });
});
