/** In-memory agents for the browser preview and the unit tests. */
import type {
  AgentClient,
  AgentCall_Serialize,
  AgentProfile_Serialize,
  Approval_Serialize,
  ClientStatus_Serialize,
  FreshToken,
  ProfileSettings,
  ServerStatus_Serialize,
} from "@/lib/bindings";

import { NEW_PROFILE } from "./levels";

const MINUTE = 60_000;
const now = Date.now();

let nextId = 3;
let profiles: AgentProfile_Serialize[] = [
  {
    id: 1,
    settings: {
      ...NEW_PROFILE,
      name: "Claude Desktop",
      grants: [{ accountId: 2, area: "mail", level: "read" }],
    },
    tokenPrefix: "fly_9sKd",
    suspended: false,
    createdAt: now - 20 * 24 * 60 * MINUTE,
    lastUsedAt: now - 3 * MINUTE,
    seen: null,
  },
  {
    id: 2,
    settings: { ...NEW_PROFILE, name: "Claude Code", level: "read" },
    tokenPrefix: "fly_Xq2a",
    suspended: true,
    createdAt: now - 4 * 24 * 60 * MINUTE,
    lastUsedAt: null,
    seen: null,
  },
];

let clients: ClientStatus_Serialize[] = [
  { client: "claudeDesktop", installed: true, running: true, linked: false, profile: null },
  { client: "claudeCode", installed: true, running: null, linked: false, profile: null },
];
/** As when the program comes in, and then does something. */
function arrive(profile: number | null, did: string | null) {
  profiles = profiles.map((p) =>
    p.id === profile
      ? {
          ...p,
          lastUsedAt: Date.now(),
          seen: { client: "claude-ai", at: Date.now(), did, open: true },
        }
      : p,
  );
}

let approvals: Approval_Serialize[] = [
  {
    id: 1,
    profile: "Claude Desktop",
    tool: "reply",
    summary: "Rispondere a mario.rossi@polito.it: «Re: Esame di Reti: date appello»",
    details: {
      facts: [
        { label: "Da", value: "niccolo@gmail.com" },
        { label: "A", value: "Mario Rossi <mario.rossi@polito.it>" },
        { label: "Oggetto", value: "Re: Esame di Reti: date appello" },
      ],
      text: "Buongiorno professore,\n\nconfermo che parteciperò all'appello del 12 febbraio.\n\nCordiali saluti",
      items: [],
    },
    createdAt: now,
    expiresAt: now + 5 * MINUTE,
  },
];

const call = (
  id: number,
  ago: number,
  title: string,
  tool: string,
  more: Partial<AgentCall_Serialize> = {},
): AgentCall_Serialize => ({
  id,
  at: now - ago * MINUTE,
  profile: "Claude Desktop",
  client: "claude-ai 1.2",
  transport: "stdio",
  tool,
  title,
  accountId: 1,
  args: "{}",
  outcome: "ok",
  error: null,
  durationMs: 42,
  undoable: false,
  undone: false,
  ...more,
});

let calls: AgentCall_Serialize[] = [
  call(6, 3, "Archivia", "archive", { args: '{"ids":["thr_12","thr_15"]}', undoable: true }),
  call(5, 4, "Leggi conversazione", "get_thread", { args: '{"thread_id":"thr_12"}' }),
  call(4, 5, "Cerca nella posta", "search_mail", { args: '{"query":"from:rossi appello"}' }),
  call(3, 60, "Invia messaggio", "send_message", {
    outcome: "rejected",
    error: "The user refused in Flymail: nothing was done.",
  }),
  call(2, 61, "Cestina", "trash", { outcome: "approved", undone: true }),
  call(1, 3000, "Crea evento", "create_event", {
    profile: "Claude Code",
    outcome: "denied",
    error: 'The profile "Claude Code" has the level "read" for the calendar of this account.',
  }),
];

const token = () =>
  `fly_${Array.from({ length: 43 }, () => "abcdefghijkmnpqrstuvwxyz23456789"[Math.floor(Math.random() * 32)]).join("")}`;

export const mockAgents = {
  server: (): ServerStatus_Serialize => ({
    http: 47833,
    httpProblem: null,
    sidecar: "/Applications/Flymail.app/Contents/MacOS/flymail-mcp",
    local: true,
  }),
  profiles: () => structuredClone(profiles),
  create(settings: ProfileSettings): FreshToken {
    const fresh = token();
    const id = nextId++;
    profiles.push({
      id,
      settings,
      tokenPrefix: fresh.slice(0, 8),
      suspended: false,
      createdAt: Date.now(),
      lastUsedAt: null,
      seen: null,
    });
    return { profile: id, token: fresh };
  },
  save(id: number, settings: ProfileSettings) {
    profiles = profiles.map((p) => (p.id === id ? { ...p, settings } : p));
  },
  rotate(id: number): FreshToken {
    const fresh = token();
    profiles = profiles.map((p) => (p.id === id ? { ...p, tokenPrefix: fresh.slice(0, 8) } : p));
    return { profile: id, token: fresh };
  },
  revoke(id: number) {
    profiles = profiles.filter((p) => p.id !== id);
    clients = clients.map((c) => (c.profile === id ? { ...c, linked: false, profile: null } : c));
  },
  clients: () => structuredClone(clients),
  link(client: AgentClient, profile: number) {
    clients = clients.map((c) => (c.client === client ? { ...c, linked: true, profile } : c));
  },
  async restartClaude() {
    await new Promise((r) => setTimeout(r, 1200));
    const profile = clients.find((c) => c.client === "claudeDesktop")!.profile;
    arrive(profile, null);
    setTimeout(() => arrive(profile, "Cerca nella posta"), 9000);
  },
  suspend(id: number, suspended: boolean) {
    profiles = profiles.map((p) => (p.id === id ? { ...p, suspended } : p));
  },
  stop() {
    profiles = profiles.map((p) => ({ ...p, suspended: true }));
    approvals = [];
  },
  approvals: () => structuredClone(approvals),
  decide(id: number) {
    const had = approvals.some((a) => a.id === id);
    approvals = approvals.filter((a) => a.id !== id);
    return had;
  },
  activity: (filter: {
    profile: number | null;
    outcome: string | null;
    changesOnly: boolean;
    before: number | null;
  }) =>
    calls.filter(
      (c) =>
        (filter.profile === null ||
          c.profile === profiles.find((p) => p.id === filter.profile)?.settings.name) &&
        (filter.outcome === null || c.outcome === filter.outcome) &&
        (!filter.changesOnly || !/^(get|list|search)_/.test(c.tool)) &&
        (filter.before === null || c.id < filter.before),
    ),
  undo(id: number) {
    calls = calls.map((c) => (c.id === id ? { ...c, undoable: false, undone: true } : c));
    return true;
  },
};
