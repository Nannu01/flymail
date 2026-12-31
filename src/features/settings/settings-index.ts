/**
 * Every setting by name, for the search in the settings and in the commander. A test compares
 * it with what the sections really show.
 */
import { score } from "@/features/command/match";

import { isPhone } from "@/lib/platform";

import { SECTIONS, type SectionId } from "./sections";

type Entry = { section: SectionId; label: string; words?: string };

const of = (section: SectionId, entries: [label: string, words?: string][]): Entry[] =>
  entries.map(([label, words]) => ({ section, label, words }));

/** Settings of a computer: a phone does not show them. */
const COMPUTER = new Set([
  "Apri Flymail all'accensione del computer",
  "Senza aprire la finestra",
  "App predefinita per la posta",
  "Pannello di lettura",
  "Barra laterale compressa",
  "Anche con il mouse",
  "Apri a schermo intero",
  "Cartella dei dati",
  "Collega il telefono",
  "Invia i testi a Claude",
]);

/** And of a phone. */
const PHONE = new Set(["Collega al computer"]);

export const hiddenHere = (label: string) => (isPhone ? COMPUTER : PHONE).has(label);

export const SETTINGS_INDEX: Entry[] = [
  ...of("phone", [
    ["Avvisi", "notifiche permesso"],
    ["Suoni e tipi di avviso", "notifiche canali vibrazione"],
    ["Colore dell'account negli avvisi", "notifiche linea anello avatar mittente stile"],
    ["Senza limiti di batteria", "sfondo risparmio energetico ritardo"],
    ["Controlla la posta", "ogni quanto minuti frequenza sfondo intervallo"],
    ["Connessione sempre attiva", "push subito istantanea tempo reale"],
  ]),
  ...of("general", [
    ["All'avvio mostra", "apertura inizio home"],
    ["Home tra le sezioni", "sidebar nascondi"],
    ["Apri Flymail all'accensione del computer", "avvio automatico login partenza sistema"],
    ["Senza aprire la finestra", "avvio nascosto barra dei menu tray"],
    ["App predefinita per la posta", "mailto link indirizzi default"],
    ["Conferma le azioni su molte conversazioni", "chiedi massa insieme"],
    ["Aiuto dell'AI", "riassunto riassumi scrivi intelligenza artificiale claude gemini nano"],
    ["Invia i testi a Claude", "ai anthropic claude code permesso privacy"],
  ]),
  ...of("appearance", [
    ["Densità", "compatta comoda righe altezza"],
    ["Dimensione del testo", "caratteri font grandezza zoom"],
    ["Righe di anteprima", "lista"],
    ["Mostra avatar", "foto immagini iniziali"],
    ["Mostra allegati nella lista", "chip file"],
    ["Indicatore dell'account", "colore striscia puntino anello"],
    ["Pannello di lettura", "posizione destra sotto layout"],
    ["Barra laterale compressa", "sidebar icone"],
    ["Adatta le mail al tema scuro", "sfondo bianco dark"],
    ["Riduci animazioni", "movimento transizioni accessibilità"],
  ]),
  ...of("home", [
    ["In «Da leggere»", "persone comunicazioni notifiche newsletter categorie"],
    ["Anche i già letti", "da leggere messaggi letti"],
    ["Anche i riquadri vuoti", "sezioni nascondi contenuti"],
    ["Lunghezza delle sezioni", "quanti elementi illimitata"],
    ["Sfondo in tutta l'app", "posta calendario contatti gmail"],
    ["Sfoca lo sfondo", "sfocato nitido"],
  ]),
  ...of("devices", [
    ["Tieni uguali i tuoi dispositivi", "sincronizza sincronizzazione telefono computer android"],
    ["Ho già un codice", "collega unisci dispositivo telefono"],
    ["Dati condivisi", "sincronizza account cartella"],
    ["Collega il telefono", "android qr codice fotocamera"],
    ["Collega al computer", "android qr codice fotocamera"],
    ["Nome di questo dispositivo", "computer telefono"],
    ["Collega un altro dispositivo", "codice telefono android"],
    ["Cambia il codice", "perso rubato sicurezza"],
    ["Disattiva la sincronizzazione", "spegni"],
  ]),
  ...of("inbox", [
    ["Messaggi per sezione", "smart inbox quanti"],
    ['Gruppo "Lette" in fondo', "smart inbox già letti"],
    ["Segna come letta", "letto automaticamente secondi"],
    ["Dopo averla archiviata o cestinata", "successiva precedente elenco"],
    ["Messaggi più recenti in alto", "ordine conversazione thread"],
  ]),
  ...of("gestures", [
    ["Scorri per agire", "swipe trackpad"],
    ["Verso destra, breve", "swipe azione"],
    ["Verso destra, lungo", "swipe azione"],
    ["Verso sinistra, breve", "swipe azione"],
    ["Verso sinistra, lungo", "swipe azione"],
    ["Distanza", "swipe sensibilità"],
    ["Anche con il mouse", "swipe trascina"],
  ]),
  ...of("compose", [
    ["Tempo per annullare l'invio", "undo ritardo secondi"],
    ["Risposta predefinita", "rispondi a tutti"],
    ["Apri a schermo intero", "finestra nuovo messaggio"],
    ["Promemoria allegati", "dimenticato avviso file"],
    ["Avviso per destinatari esterni", "dominio organizzazione"],
  ]),
  ...of("calendar", [
    ["La settimana comincia di", "lunedì domenica primo giorno"],
    ["La giornata comincia alle", "ore lavorative inizio"],
    ["La giornata finisce alle", "ore lavorative fine"],
    ["Mostra sabato e domenica", "fine settimana weekend"],
    ["Mostra i numeri delle settimane"],
    ["Mostra gli inviti rifiutati", "eventi"],
    ["Durata dei nuovi eventi", "minuti"],
    ["Promemoria dei nuovi eventi", "avviso notifica"],
    ["Calendario dei nuovi eventi", "predefinito"],
    ["Ordina i contatti per", "nome cognome rubrica"],
  ]),
  ...of("notifications", [
    [
      "Avvisami per",
      "avvisi posta nuovi messaggi tutto nessuno categorie persone comunicazioni newsletter",
    ],
    ["Anteprima del messaggio", "contenuto riservatezza"],
    ["Eventi del calendario", "promemoria appuntamenti"],
    ["Ricorda dopo", "promemoria avvisi"],
    ["Suono", "audio muto"],
    ["Ore di silenzio", "non disturbare notte"],
  ]),
  ...of("privacy", [
    ["Immagini remote nei messaggi", "blocca carica"],
    ["Blocca i tracciatori", "pixel tracciamento immagini privacy"],
    ["Link senza tracciamento", "utm parametri pulizia"],
    ["Gravatar", "avatar foto mittenti"],
    ["Libravatar", "avatar foto mittenti"],
    ["Loghi BIMI", "avatar aziende mittenti"],
    ["Icone dei siti", "avatar favicon mittenti"],
  ]),
  ...of("updates", [
    ["Versione installata", "aggiorna nuova versione"],
    ["Controlla automaticamente", "aggiornamenti"],
    ["Novità delle versioni", "note di rilascio cambiamenti correzioni changelog"],
  ]),
  ...of("advanced", [
    ["Esporta le impostazioni", "backup salva file"],
    ["Importa le impostazioni", "backup ripristina file"],
    ["Ricostruisci l'indice di ricerca", "cerca non trova"],
    ["Svuota la cache", "spazio immagini"],
    ["Registro dettagliato", "log problemi debug"],
    ["Cartella dei dati", "database file log"],
  ]),
].filter((e) => SECTIONS.some((s) => s.id === e.section) && !hiddenHere(e.label));

/** What a whole section is about, when what it holds has no name of its own. */
const SECTION_WORDS: Partial<Record<SectionId, string>> = {
  appearance: "tema chiaro scuro colore accento",
  home: "sfondo riquadri disposizione personalizza",
  accounts: "aggiungi gmail icloud imap password colore nome ordine",
  inbox: "smart inbox sezioni schede classica regole categorie correzioni impara spam",
  signatures: "firma",
  templates: "modello risposta pronta",
  shortcuts: "tastiera tasti",
  agents: "claude mcp collegamento permessi token",
  updates: "token github",
  phone: "android batteria permessi sfondo",
  about: "versione database piattaforma",
};

/** The settings that answer the text, the best first. A label alone means a whole section. */
export function searchSettings(query: string): { section: SectionId; label: string }[] {
  const all = [
    ...SECTIONS.map((s) => ({ section: s.id, label: s.label, words: SECTION_WORDS[s.id] })),
    ...SETTINGS_INDEX,
  ];
  return all
    .map((e) => ({ e, rank: score(e, query) }))
    .filter((x): x is { e: (typeof all)[number]; rank: number } => x.rank !== null)
    .sort((a, b) => a.rank - b.rank)
    .slice(0, 14)
    .map(({ e }) => ({ section: e.section, label: e.label }));
}
