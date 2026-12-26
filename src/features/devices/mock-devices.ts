/** The user's devices for the browser preview. */
import type {
  AccountElsewhere_Serialize,
  DeviceStatus_Serialize,
  QrCode,
  Scanned_Serialize,
} from "@/lib/bindings";

const OFF: DeviceStatus_Serialize = {
  account: null,
  name: "MacBook di prova",
  others: [],
  last: null,
  problem: null,
  detail: null,
};

let status = OFF;
let code = "7K3M-9QXD-0R4T-W6ZN-8HPC-2VEJ-5SGA";
let elsewhere: AccountElsewhere_Serialize[] = [
  {
    key: "account/imap/niccolo@esempio.it",
    provider: "imap",
    email: "niccolo@esempio.it",
    displayName: "Niccolò",
    label: "Esempio",
    color: "palette:teal",
    services: { mail: true, calendar: false, contacts: false },
    imap: {
      host: "imap.esempio.it",
      port: 993,
      security: "implicit",
      username: "niccolo@esempio.it",
      auth: "auto",
      legacy: null,
    },
    smtp: {
      host: "smtp.esempio.it",
      port: 465,
      security: "implicit",
      username: "niccolo@esempio.it",
      auth: "auto",
      legacy: null,
    },
  },
];

export const mockDevices = {
  status: () => status,
  start(account: number) {
    status = {
      ...status,
      account,
      last: Date.now(),
      others: [
        { id: "p", name: "Pixel 10 Pro", platform: "android", at: Date.now() - 4 * 60_000 },
        { id: "w", name: "PC-STUDIO", platform: "windows", at: Date.now() - 3 * 86_400_000 },
      ],
    };
  },
  join(written: string) {
    if (written.replace(/[^a-z0-9]/gi, "").length !== 28)
      throw { kind: "invalid", message: "Il codice non è scritto correttamente" };
    this.start(1);
  },
  stop() {
    status = OFF;
  },
  now() {
    status = { ...status, last: Date.now() };
  },
  code: () => code,
  /** Not a real code: only something like one to look at. */
  pairingCode(): QrCode {
    let path = "";
    for (let y = 0; y < 73; y++)
      for (let x = 0; x < 73; x++)
        if ((x * 7 + y * 13 + x * y) % 5 < 2) path += `M${x} ${y}h1v1h-1z`;
    return { size: 73, path };
  },
  scan: (): Scanned_Serialize => ({ account: elsewhere[0]!, here: false }),
  renew() {
    code = "4D7Q-1MZX-9C2K-H0RV-E6TN-3WYB-8PJF";
    status = { ...status, others: [] };
  },
  rename(name: string) {
    status = { ...status, name };
  },
  dismiss(id: string) {
    status = { ...status, others: status.others.filter((d) => d.id !== id) };
  },
  elsewhere: () => (status.account === null ? [] : elsewhere),
  hide(key: string) {
    elsewhere = elsewhere.filter((a) => a.key !== key);
  },
};
