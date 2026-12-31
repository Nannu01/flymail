/** The preview in a browser has no model: it answers with what one would write. */
import { DAY, HOUR, LOCAL_ZONE, MINUTE, startOfDay, utcDay } from "@/features/calendar/time";
import type {
  AiCheck_Serialize,
  AiComputer_Serialize,
  AiProgress_Serialize,
  AiDraft_Serialize,
  AiStatus_Serialize,
  AiTask,
  Brief_Serialize,
  AiSearch_Serialize,
  Command,
  EventFields_Serialize,
  FoundCounts_Serialize,
  FoundEvent_Serialize,
  FoundKind_Serialize,
  FoundState,
  Found_Serialize,
  MailFindings_Serialize,
  PhoneModel_Serialize,
  QuickReply,
  Report_Serialize,
  Step_Serialize,
} from "@/lib/bindings";
import { mockDevices } from "@/features/devices/mock-devices";
import { isPhone } from "@/lib/platform";

import type { Doing } from "./doing";

const later = <T>(value: T, ms = 1200) => new Promise<T>((r) => setTimeout(() => r(value), ms));

const NOTHING: FoundEvent_Serialize = {
  kind: "other",
  title: null,
  start: null,
  end: null,
  place: null,
  from: null,
  to: null,
  number: null,
  code: null,
  seat: null,
  company: null,
  price: null,
  method: null,
  note: null,
  done: false,
};

const today = startOfDay(new Date()).getTime();
const timed = (days: number, hour: number, minutes: number) => ({
  start: today + days * DAY + hour * HOUR,
  end: today + days * DAY + hour * HOUR + minutes * MINUTE,
  allDay: false,
  timeZone: LOCAL_ZONE,
});
const whole = (days: number, length = 1) => {
  const start = utcDay(new Date(today + days * DAY));
  return { start, end: start + length * DAY, allDay: true, timeZone: null };
};

/** One of each kind, in turn. */
const SAMPLES: Pick<Found_Serialize, "what" | "when">[] = [
  {
    what: {
      ...NOTHING,
      kind: "train",
      title: "Treno per Milano",
      from: "Torino Porta Susa",
      to: "Milano Centrale",
      number: "FR 9612",
      code: "KT4R9P",
      seat: "Carrozza 4, posto 12A",
      company: "Trenitalia",
      price: "29,90 €",
    },
    when: timed(3, 9.2, 52),
  },
  {
    what: {
      ...NOTHING,
      kind: "parcel",
      title: "Consegna Amazon",
      number: "402-8837264",
      company: "Amazon",
      note: "Tastiera meccanica e un cavo USB-C",
    },
    when: whole(1),
  },
  {
    what: {
      ...NOTHING,
      kind: "health",
      title: "Visita dal dentista",
      place: "Studio Bianchi, via Po 12, Torino",
      company: "Studio Bianchi",
      note: "Portare la tessera sanitaria",
    },
    when: timed(6, 16.5, 45),
  },
  {
    what: {
      ...NOTHING,
      kind: "hotel",
      title: "Hotel Laguna, Venezia",
      place: "Cannaregio 210, Venezia",
      code: "BK-55201",
      company: "Booking",
      price: "184 €",
    },
    when: whole(12, 3),
  },
  {
    what: {
      ...NOTHING,
      kind: "flight",
      title: "Volo per Parigi",
      from: "Torino TRN",
      to: "Parigi CDG",
      number: "AF 1103",
      code: "QX8L2M",
      seat: "21C",
      company: "Air France",
    },
    when: timed(20, 7.75, 95),
  },
  {
    what: {
      ...NOTHING,
      kind: "exam",
      title: "Esame di Reti",
      place: "Aula 5, Politecnico",
      note: "Iscrizioni entro tre giorni prima",
    },
    when: timed(9, 9, 120),
  },
  {
    what: {
      ...NOTHING,
      kind: "bill",
      title: "Bolletta della luce",
      company: "Enel Energia",
      number: "4432-2027",
      price: "64,20 €",
    },
    when: whole(4),
  },
  {
    what: {
      ...NOTHING,
      kind: "task",
      title: "Consegnare l'assignment di Reti",
      company: "Politecnico di Torino",
      start: "x",
      note: "Un solo PDF sul portale, massimo 10 pagine",
    },
    when: { ...timed(2, 23.98, 1) },
  },
  {
    what: {
      ...NOTHING,
      kind: "task",
      title: "Compilare il modulo di iscrizione",
      note: "Serve il numero di matricola",
    },
    when: null,
  },
  {
    what: {
      ...NOTHING,
      kind: "payment",
      title: "Cuffie senza fili",
      company: "MediaWorld",
      number: "8KJ20391XL",
      price: "89,90 €",
      method: "PayPal",
      done: true,
    },
    when: whole(-1),
  },
  {
    what: {
      ...NOTHING,
      kind: "delivery",
      title: "Sushi da Kiko",
      company: "Glovo",
      number: "GL-88120",
      price: "23,40 €",
      place: "Corso Duca degli Abruzzi 24",
    },
    when: timed(0, 20.5, 0.5),
  },
  {
    what: { ...NOTHING, kind: "deadline", title: "Scade la tessera della biblioteca" },
    when: whole(1),
  },
];

const found = new Map<number, Found_Serialize[]>();
/** A third of the conversations, always the same ones. */
const sampleOf = (message: number) => {
  const thread = Math.floor(message / 100);
  return thread % 3 === 1 ? SAMPLES[Math.floor(thread / 3) % SAMPLES.length]! : null;
};

/** Who listens to what it is doing, in place of the events of the app. */
export const mockDoing = new Set<(d: Doing) => void>();
let told = 0;
async function doing(tool: string, args: Record<string, unknown>, ms: number, step?: number) {
  if (stopped) return;
  const d = { id: ++told, step: step ?? null, tool, args };
  mockDoing.forEach((tell) => tell({ ...d, state: "running" }));
  await later(null, ms);
  const waits = step === undefined && /^(create|send)_/.test(tool);
  mockDoing.forEach((tell) => tell({ ...d, state: waits ? "ready" : "done" }));
}

let steps: Step_Serialize[] = [];
let stopped = false;
let looked = 3120;
let asked = 0;

export const mockAi = {
  /** It goes on while somebody looks. */
  progress: (): AiProgress_Serialize => {
    looked = Math.min(looked + 57, 8914);
    return {
      state: looked < 8914 ? "reading" : "done",
      total: 8914,
      looked,
      until: null,
      device: null,
    };
  },
  /** The option on the computer turns on after a few looks. */
  computers: (): AiComputer_Serialize[] =>
    mockDevices
      .status()
      .others.filter((d) => d.platform !== "android")
      .map((d) => ({ id: d.id, name: d.name, platform: d.platform, ready: ++asked > 3 || null })),
  status: (relay: boolean): AiStatus_Serialize => ({
    engine: isPhone && !relay ? "nano" : "claude",
    state: "ready",
    megabytes: null,
  }),
  summarize: () =>
    later(
      "Il gruppo ha quasi finito il progetto e chiede una revisione prima della consegna.\n- Rileggere il capitolo 3 entro giovedì 7 gennaio\n- Incontro venerdì alle 15:00 in aula studio",
    ),
  write: (task: AiTask, wish: string, text: string): Promise<AiDraft_Serialize> =>
    later(
      task === "write"
        ? {
            subject: "Una richiesta",
            text: `Buongiorno,\n\nle scrivo per questo: ${wish}.\n\nGrazie e buona giornata`,
          }
        : { subject: null, text: `${text.trim()}\n\n(${task})` },
    ),
  check: (): Promise<AiCheck_Serialize> =>
    later({
      program: isPhone ? null : "/Users/niccolo/.local/bin/claude",
      version: isPhone ? null : "2.1.358",
      answers: true,
      seconds: 2.4,
      model: isPhone ? "nano-v3" : "claude-haiku-5-5",
      problem: null,
      detail: null,
    }),
  translate: () =>
    later(
      "Ciao,\n\ngrazie per esserti iscritto al seminario. Ti aspettiamo giovedì alle 14:00 nella sala grande: porta il portatile e un documento.\n\nA presto",
    ),
  replies: (): Promise<QuickReply[]> =>
    later([
      { label: "Accetta", text: "Ciao,\n\nperfetto, per me va benissimo.\n\nA presto\nNiccolò" },
      {
        label: "Prendi tempo",
        text: "Ciao,\n\ngrazie del messaggio. Ci guardo con calma e ti rispondo entro domani.\n\nNiccolò",
      },
      {
        label: "Rifiuta con garbo",
        text: "Ciao,\n\ngrazie per aver pensato a me, ma questa volta non riesco.\n\nAlla prossima\nNiccolò",
      },
    ]),
  events: (message: number): MailFindings_Serialize => ({
    looked: found.has(message),
    likely: !found.has(message) && sampleOf(message) !== null,
    items: found.get(message) ?? [],
  }),
  async findEvents(message: number): Promise<MailFindings_Serialize> {
    const sample = await later(sampleOf(message));
    if (!found.has(message))
      found.set(message, sample ? [{ ...sample, state: "proposed", event: null }] : []);
    return this.events(message);
  },
  addEvent(message: number, which: number): Found_Serialize {
    const all = [...found.get(message)!];
    all[which] = { ...all[which]!, state: "added", event: 1 };
    found.set(message, all);
    return all[which];
  },
  markFound(message: number, which: number, state: FoundState): void {
    const all = [...found.get(message)!];
    const f = all[which]!;
    // As the app does: a bill that was paid is a payment.
    const swap: Partial<FoundEvent_Serialize> =
      state === "done" && f.what.kind === "bill"
        ? { kind: "payment", done: true }
        : state === "proposed" && f.state === "done" && f.what.kind === "payment"
          ? { kind: "bill", done: false }
          : {};
    all[which] = { ...f, what: { ...f.what, ...swap }, state };
    found.set(message, all);
  },
  changeKind(message: number, which: number, kind: FoundKind_Serialize): Found_Serialize {
    const all = [...found.get(message)!];
    const old = all[which]!;
    all[which] = { ...old, what: { ...old.what, kind }, was: old.was ?? old.what.kind };
    found.set(message, all);
    return all[which];
  },
  kinds: (): FoundCounts_Serialize => ({
    groups: [
      { group: "todo", count: 9 },
      { group: "expenses", count: 18 },
      { group: "deliveries", count: 12 },
      { group: "tickets", count: 8 },
      { group: "bookings", count: 1 },
      { group: "plans", count: 2 },
    ],
    kinds: [
      { kind: "payment", count: 14 },
      { kind: "bill", count: 4 },
      { kind: "delivery", count: 3 },
      { kind: "parcel", count: 9 },
      { kind: "task", count: 6 },
      { kind: "train", count: 5 },
      { kind: "flight", count: 1 },
      { kind: "show", count: 2 },
      { kind: "deadline", count: 3 },
      { kind: "exam", count: 2 },
      { kind: "hotel", count: 1 },
    ],
  }),
  search: (wish: string): Promise<AiSearch_Serialize> =>
    later({
      query: /luca|giulia/i.test(wish) ? "from:luca newer_than:1y" : "progetto OR esame",
      meaning: "messaggi sul progetto e sugli esami",
    }),
  phoneModels: (): PhoneModel_Serialize[] =>
    isPhone
      ? [
          { id: "auto", state: "ready", name: "nano-v3" },
          { id: "fast", state: "downloadable", name: null },
          { id: "full", state: "ready", name: "nano-v3" },
          { id: "preview", state: "missing", name: null },
        ]
      : [],
  eventFields(message: number, which: number): EventFields_Serialize {
    const { what, when } = found.get(message)![which]!;
    return {
      summary: what.title ?? "",
      description: [what.number, what.code, what.seat, what.note].filter(Boolean).join("\n"),
      location: what.place ?? what.from ?? "",
      when: when ?? whole(0),
      recurrence: [],
      attendees: [],
      reminders: null,
      busy: true,
      call: null,
    };
  },
  brief: (): Promise<Brief_Serialize | null> =>
    later({
      text: "Giornata tranquilla al mattino, più piena nel pomeriggio: due persone aspettano una risposta.",
      points: [
        { kind: "reply", text: "Giulia aspetta la conferma per la cena di sabato", ref: "thr_1" },
        { kind: "deadline", text: "Consegna del progetto di Reti entro domani sera", ref: "thr_3" },
        { kind: "event", text: "Lezione alle 14:30 in aula 7", ref: "evt_1" },
      ],
    }),
  async command(c: Command): Promise<Report_Serialize> {
    stopped = false;
    await later(null, 700);
    await doing("search_contacts", { query: "Mario Rossi" }, 700);
    await doing("list_events", { start: "2027-01-01", end: "2027-01-01" }, 800);
    await doing("search_mail", { query: "from:mario is:unread newer_than:7d" }, 900);
    if (!c.text.includes("?")) {
      await doing("create_event", { summary: "Riunione con Mario" }, 700);
      await doing("send_message", { subject: "Riunione domani alle 15:00" }, 900);
    }
    await later(null, 600);
    if (stopped) throw { kind: "aiFailed", message: "interrotto" };
    const question = c.text.includes("?") || /^(quand|che|cosa|chi|quant|trova)/i.test(c.text);
    if (question) {
      steps = [];
      return {
        text: "Hai due impegni domani:\n- [Lezione di Reti](evt_1) alle 14:30\n- [Cena con Giulia](evt_2) alle 20:00\nGiulia ti ha anche scritto [un messaggio](thr_1) sull'orario.",
        steps,
      };
    }
    const now = c.autonomy === "free";
    const state = now ? "done" : "waiting";
    const link = now ? "https://meet.google.com/abc-defg-hij" : null;
    steps = [
      {
        id: 1,
        tool: "create_event",
        area: "calendar",
        summary: "Creare l’evento «Riunione con Mario»",
        details: {
          facts: [
            { label: "Quando", value: "Domani 15:00 – 16:00" },
            { label: "Invitati", value: "mario.rossi@example.com" },
            { label: "Videochiamata", value: "Google Meet" },
          ],
          text: null,
          items: [],
        },
        state,
        error: null,
        delicate: true,
        target: now ? "evt_1" : null,
        link,
        undo: null,
      },
      {
        id: 2,
        tool: "send_message",
        area: "mail",
        summary: "Inviare «Riunione domani alle 15:00» a mario.rossi@example.com",
        details: {
          facts: [
            { label: "Da", value: "niccolo@gmail.com" },
            { label: "A", value: "mario.rossi@example.com" },
            { label: "Oggetto", value: "Riunione domani alle 15:00" },
          ],
          text: "Ciao Mario,\n\nti va se ci vediamo domani alle 15:00 per un'oretta? Ecco il link:\nhttps://meet.google.com/evento-1\n\nA domani",
          items: [],
        },
        state,
        error: null,
        delicate: true,
        target: null,
        link: null,
        undo: null,
      },
      {
        id: 3,
        tool: "archive",
        area: "mail",
        summary: "Archiviare 12 conversazioni",
        details: { facts: [], text: null, items: ["Offerte della settimana", "Novità di gennaio"] },
        state: c.autonomy === "review" ? "waiting" : "done",
        error: null,
        delicate: false,
        target: "thr_4",
        link: null,
        undo: c.autonomy === "review" ? null : 7,
      },
    ];
    return {
      text: now
        ? "Fatto: ho creato la riunione e ho scritto a Mario con il link."
        : "Ho preparato la riunione di domani con il link Meet e l'invito per Mario.",
      steps,
    };
  },
  async start(chosen: number[]): Promise<Step_Serialize[]> {
    for (const id of chosen) {
      const { tool, summary } = steps.find((s) => s.id === id)!;
      await doing(tool, { subject: summary }, 1100, id);
      steps = steps.map((s) =>
        s.id === id
          ? {
              ...s,
              state: "done",
              undo: s.tool === "archive" ? 7 : null,
              link: s.tool === "create_event" ? "https://meet.google.com/abc-defg-hij" : null,
              target: s.tool === "create_event" ? "evt_1" : s.target,
            }
          : s,
      );
    }
    return steps;
  },
  stop() {
    stopped = true;
  },
};
