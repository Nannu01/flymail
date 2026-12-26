import type { Folder_Serialize } from "@/lib/bindings";

import { buildFolders } from "./data";
import { mockMail } from "./mock-backend";
import { recipientsLine } from "./people";
import { toSummary, type Account } from "./types";

const account = (id: number, label: string): Account => ({
  id,
  provider: "gmail",
  email: `${label.toLowerCase()}@gmail.com`,
  displayName: label,
  label,
  color: "palette:blue",
  status: "ok",
  statusDetail: null,
  signatureNew: null,
  signatureReply: null,
  legacy: false,
  icon: "auto",
  photo: null,
  providerPhoto: null,
  services: { mail: true, calendar: true, contacts: true },
});

const folder = (
  id: number,
  accountId: number,
  role: string,
  extra: Partial<Folder_Serialize> = {},
): Folder_Serialize => ({
  id,
  accountId,
  remoteId: role.toUpperCase(),
  name: role,
  role,
  color: null,
  hidden: false,
  total: 10,
  unread: 2,
  ...extra,
});

describe("buildFolders", () => {
  const accounts = [account(1, "Gmail"), account(2, "Lavoro")];
  const rows = [
    folder(11, 1, "inbox"),
    folder(12, 1, "sent"),
    folder(13, 1, "custom", { name: "Università", color: "#16a766" }),
    folder(14, 1, "custom", { name: "Promozioni", hidden: true }),
    folder(21, 2, "inbox", { unread: 5 }),
    folder(22, 2, "custom", { name: "Archivio fatture" }),
  ];
  const folders = buildFolders(accounts, rows);

  it("unifies roles across accounts", () => {
    const inbox = folders.find((f) => f.key === "all:inbox")!;
    expect(inbox.folderIds).toEqual([11, 21]);
    expect(inbox.unread).toBe(7);
    // Unread counts of sent mail are noise.
    expect(folders.find((f) => f.key === "all:sent")!.unread).toBe(0);
  });

  it("lists each account's system folders, then labels by name, without hidden ones", () => {
    const mine = folders.filter((f) => f.accountId === 1).map((f) => f.name);
    expect(mine).toEqual(["inbox", "sent", "Università"]);
    expect(folders.find((f) => f.name === "Università")!.color).toBe("#16a766");
  });

  it("counts the drafts of the accounts and those only on this device", () => {
    const drafts = [folder(15, 1, "drafts", { total: 3 }), folder(25, 2, "drafts", { total: 1 })];
    const found = buildFolders(accounts, [...rows, ...drafts], 0, [2]);
    const total = (key: string) => found.find((f) => f.key === key)!.total;
    expect([total("all:drafts"), total("1:15"), total("2:25")]).toEqual([5, 3, 2]);
  });

  it("always offers a unified inbox, even with no accounts", () => {
    expect(buildFolders([], []).map((f) => f.key)).toEqual(["all:inbox"]);
  });
});

describe("recipientsLine", () => {
  const a = (email: string, name: string | null = null) => ({ email, name });
  it("puts me first and counts the others", () => {
    const m = { to: [a("anna@x.it", "Anna Rossi"), a("ME@gmail.com")], cc: [a("luca@y.it")] };
    expect(recipientsLine(m, "me@gmail.com")).toBe("a me, Anna e altri 1");
  });
  it("is empty without recipients", () => {
    expect(recipientsLine({ to: [], cc: [] }, "me@gmail.com")).toBe("");
  });
});

describe("browser mock of the backend", () => {
  it("pages threads with a keyset cursor, newest first", async () => {
    const [inbox] = (await mockMail.listFolders()).filter((f) => f.role === "inbox");
    const query = { folders: [inbox!.id], category: null, filter: "all" as const, limit: 50 };
    const first = await mockMail.listThreads({ ...query, after: null });
    const last = first[first.length - 1]!;
    const second = await mockMail.listThreads({
      ...query,
      after: { at: last.lastMessageAt, id: last.id },
    });
    expect(first).toHaveLength(50);
    expect(second[0]!.lastMessageAt).toBeLessThanOrEqual(last.lastMessageAt);
    expect(new Set([...first, ...second].map((t) => t.id)).size).toBe(100);
    expect(toSummary(first[0]!).participants.length).toBeGreaterThan(0);
  });
});
