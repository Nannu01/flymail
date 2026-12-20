/**
 * Deterministic fake mailbox for phase 1 (no backend mail yet). Generates up to 50,000
 * threads so we can measure list virtualization with a realistic volume.
 */
import { kindOf, type AttachmentKind } from "@/lib/attachments";

import type { Account, Category, Folder, FolderRole, Person, ThreadSummary } from "./types";

export const FAKE_ACCOUNTS: Account[] = [
  { id: "gmail", label: "Gmail", email: "niccolo@gmail.com", color: "palette:red", legacy: false },
  {
    id: "polito",
    label: "PoliTo",
    email: "s123456@studenti.polito.it",
    color: "palette:blue",
    legacy: true,
  },
  {
    id: "icloud",
    label: "iCloud",
    email: "niccolo@icloud.com",
    color: "palette:teal",
    legacy: false,
  },
  { id: "tim", label: "TimMail", email: "niccolo@tim.it", color: "palette:amber", legacy: false },
];

/** Small, fast, seedable PRNG (mulberry32) so the fake data is identical on every run. */
export function prng(seed: number) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const PEOPLE: Person[] = [
  { name: "Mario Rossi", email: "mario.rossi@polito.it" },
  { name: "Giulia Bianchi", email: "giulia.bianchi@gmail.com" },
  { name: "Luca Ferrari", email: "luca.ferrari@icloud.com" },
  { name: "Anna Esposito", email: "anna.esposito@studenti.polito.it" },
  { name: "Marco Romano", email: "marco.romano@outlook.it" },
  { name: "Sara Colombo", email: "sara.colombo@gmail.com" },
  { name: "Francesca Ricci", email: "f.ricci@polito.it" },
  { name: "Davide Marino", email: "davide.marino@libero.it" },
  { name: "Chiara Greco", email: "chiara.greco@gmail.com" },
  { name: "Mamma", email: "mamma@tim.it" },
];

const BRANDS: Person[] = [
  { name: "Amazon.it", email: "ordini@amazon.it", brand: true },
  { name: "GitHub", email: "noreply@github.com", brand: true },
  { name: "Trenitalia", email: "noreply@trenitalia.it", brand: true },
  { name: "Politecnico di Torino", email: "comunicazioni@polito.it", brand: true },
  { name: "Il Post", email: "newsletter@ilpost.it", brand: true },
  { name: "Spotify", email: "no-reply@spotify.com", brand: true },
];

type Template = { category: Category; subject: string; snippet: string; from: "people" | Person };

const TEMPLATES: Template[] = [
  {
    category: "people",
    from: "people",
    subject: "Esame di Reti: date appello",
    snippet:
      "Gentili studenti, le date dell'appello di febbraio sono state pubblicate sul portale…",
  },
  {
    category: "people",
    from: "people",
    subject: "Domenica pranzo?",
    snippet: "Ciao! Domenica siamo tutti a casa, vieni anche tu? Porta il dolce se riesci.",
  },
  {
    category: "people",
    from: "people",
    subject: "Relazione di laboratorio",
    snippet: "Ti mando la bozza della relazione, dimmi se ti torna la parte sui risultati.",
  },
  {
    category: "people",
    from: "people",
    subject: "Re: progetto di gruppo",
    snippet: "Ho sistemato il diagramma delle classi, ora manca solo la parte di test.",
  },
  {
    category: "people",
    from: "people",
    subject: "Foto della gita",
    snippet: "Eccole finalmente! Alcune sono venute benissimo, guarda quella al lago.",
  },
  {
    category: "communications",
    from: BRANDS[3]!,
    subject: "Avviso: chiusura aule studio",
    snippet: "Si comunica che le aule studio resteranno chiuse durante il periodo natalizio…",
  },
  {
    category: "communications",
    from: BRANDS[3]!,
    subject: "Bando borse di studio 2027",
    snippet: "È stato pubblicato il bando per le borse di studio. Scadenza domande: 31 gennaio.",
  },
  {
    category: "notifications",
    from: BRANDS[0]!,
    subject: "Il tuo ordine è stato spedito",
    snippet: "Il pacco arriverà entro giovedì. Segui la spedizione dal link qui sotto.",
  },
  {
    category: "notifications",
    from: BRANDS[1]!,
    subject: "[flymail] CI passata su main",
    snippet: "All checks have passed for commit 37b2e7b on branch main.",
  },
  {
    category: "notifications",
    from: BRANDS[2]!,
    subject: "Il tuo biglietto Torino → Firenze",
    snippet: "Frecciarossa 9531, carrozza 7, posto 12A. Buon viaggio!",
  },
  {
    category: "newsletters",
    from: BRANDS[4]!,
    subject: "Le cose da sapere oggi",
    snippet: "Le notizie più importanti della giornata, spiegate bene e in poche righe.",
  },
  {
    category: "newsletters",
    from: BRANDS[5]!,
    subject: "La tua playlist della settimana",
    snippet: "Abbiamo messo insieme nuove canzoni che pensiamo ti piaceranno.",
  },
];

const FILES = [
  "Calendario_appelli.pdf",
  "Relazione_laboratorio_v2.docx",
  "Voti_parziali.xlsx",
  "Slide_lezione_12.pptx",
  "IMG_2041.jpg",
  "IMG_2042.jpg",
  "progetto.zip",
  "main.rs",
  "invito.ics",
  "Ricevuta.pdf",
];

const ROLES: FolderRole[] = ["inbox", "inbox", "inbox", "inbox", "inbox", "archive", "sent"];

export function generateThreads(count: number, seed = 42, now = Date.now()): ThreadSummary[] {
  const rand = prng(seed);
  const pick = <T>(list: readonly T[]): T => list[Math.floor(rand() * list.length)] as T;
  const threads: ThreadSummary[] = [];
  let t = now;
  for (let i = 0; i < count; i++) {
    // Messages get sparser going back in time: a few minutes apart at first, then hours.
    t -= Math.floor((i < 40 ? 20 : 90) * 60_000 * (0.2 + rand() * 1.6));
    const tpl = pick(TEMPLATES);
    const sender = tpl.from === "people" ? pick(PEOPLE) : tpl.from;
    const participants: Person[] = [sender];
    if (tpl.from === "people" && rand() < 0.3) participants.push(pick(PEOPLE));
    const attachments: ThreadSummary["attachments"] = [];
    const nAtt = rand() < 0.25 ? 1 + Math.floor(rand() * 3) : 0;
    for (let a = 0; a < nAtt; a++) {
      const name = pick(FILES);
      attachments.push({
        name,
        kind: kindOf(name) as AttachmentKind,
        size: Math.floor(20_000 + rand() * 6_000_000),
      });
    }
    threads.push({
      id: i + 1,
      accountId: pick(FAKE_ACCOUNTS).id,
      folderRole: pick(ROLES),
      subject: tpl.subject,
      snippet: tpl.snippet,
      participants,
      messageCount: rand() < 0.3 ? 2 + Math.floor(rand() * 5) : 1,
      lastMessageAt: t,
      unread: i < 12 ? rand() < 0.7 : rand() < 0.006,
      starred: rand() < 0.05,
      hasInvite: attachments.some((a) => a.kind === "calendar"),
      category: tpl.category,
      attachments,
    });
  }
  return threads;
}

export function fakeFolders(threads: ThreadSummary[]): Folder[] {
  const unread = (accountId: string | null, role: FolderRole) =>
    threads.filter(
      (t) => t.unread && t.folderRole === role && (accountId === null || t.accountId === accountId),
    ).length;
  const unified: Folder[] = [
    {
      id: "all:inbox",
      accountId: null,
      role: "inbox",
      name: "Posta in arrivo",
      unread: unread(null, "inbox"),
    },
    { id: "all:starred", accountId: null, role: "starred", name: "Speciali", unread: 0 },
    { id: "all:drafts", accountId: null, role: "drafts", name: "Bozze", unread: 0 },
    { id: "all:sent", accountId: null, role: "sent", name: "Inviati", unread: 0 },
    { id: "all:archive", accountId: null, role: "archive", name: "Archivio", unread: 0 },
    { id: "all:trash", accountId: null, role: "trash", name: "Cestino", unread: 0 },
  ];
  const perAccount = FAKE_ACCOUNTS.flatMap((a) => [
    {
      id: `${a.id}:inbox`,
      accountId: a.id,
      role: "inbox" as const,
      name: "Posta in arrivo",
      unread: unread(a.id, "inbox"),
    },
    { id: `${a.id}:sent`, accountId: a.id, role: "sent" as const, name: "Inviati", unread: 0 },
    {
      id: `${a.id}:archive`,
      accountId: a.id,
      role: "archive" as const,
      name: "Archivio",
      unread: 0,
    },
  ]);
  return [...unified, ...perAccount];
}

/** Threads visible in a folder, newest first. */
export function threadsInFolder(threads: ThreadSummary[], folderId: string): ThreadSummary[] {
  const [scope, role] = folderId.split(":") as [string, FolderRole];
  return threads.filter((t) => {
    if (scope !== "all" && t.accountId !== scope) return false;
    if (role === "starred") return t.starred;
    return t.folderRole === role;
  });
}
