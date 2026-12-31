/** Settings → Home: its sections, how they are laid out, and what is behind them. */
import { ArrowDown, ArrowUp } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { useNow } from "@/features/calendar/now";
import { Backdrop } from "@/features/home/backdrop";
import { BACKDROPS } from "@/features/home/backdrops";
import { momentOf } from "@/features/home/greeting";
import type { HomeCard, HomeLayout, WindowTone } from "@/lib/bindings";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import { useEffectiveTheme } from "@/lib/theme";
import { cn } from "@/lib/utils";

import { CategoryChoice } from "./category-choice";
import { Row } from "./row";

const CARDS: Record<HomeCard, { label: string; hint: string }> = {
  brief: {
    label: "Il punto della giornata",
    hint: "Un pulsante in cima: l'AI riassume la giornata quando lo premi.",
  },
  mail: { label: "Da leggere", hint: "I messaggi nuovi della posta in arrivo." },
  calendar: { label: "Prossimi impegni", hint: "Oggi e i sei giorni dopo." },
  starred: { label: "Speciali", hint: "Le conversazioni con la stella." },
  reminders: { label: "Ricorda dopo", hint: "Quelle che torneranno in arrivo." },
  counters: { label: "Altro in arrivo", hint: "Le categorie e le bozze, solo i numeri." },
};

const LAYOUTS: { id: HomeLayout; label: string; shape: string[] }[] = [
  {
    id: "columns",
    label: "Due colonne",
    shape: ["col-span-3 row-span-3", "col-span-3 row-span-3"],
  },
  {
    id: "side",
    label: "Una in evidenza",
    shape: ["col-span-4 row-span-6", "col-span-2 row-span-3", "col-span-2 row-span-3"],
  },
  { id: "single", label: "Una sotto l'altra", shape: ["col-span-4 col-start-2 row-span-3"] },
];

export function HomeSection() {
  const { home } = useSettings();
  const { setHome } = useUpdateSettings();
  const cards = [
    ...home.cards.filter((c) => c.card === "brief"),
    ...home.cards.filter((c) => c.card !== "brief"),
  ];
  const fixed = cards[0]?.card === "brief" ? 1 : 0;
  const move = (index: number, by: number) => {
    const [card] = cards.splice(index, 1);
    cards.splice(index + by, 0, card!);
    setHome({ cards });
  };
  return (
    <div className="flex flex-col">
      <div className="pb-5">
        <h3 className="mb-3 text-sm font-medium">Disposizione</h3>
        <div
          role="radiogroup"
          aria-label="Disposizione"
          className="flex gap-4 phone:grid phone:grid-cols-3 phone:gap-2.5"
        >
          {LAYOUTS.map(({ id, label, shape }) => (
            <button
              key={id}
              type="button"
              role="radio"
              aria-checked={home.layout === id}
              onClick={() => setHome({ layout: id })}
              className="group flex min-w-0 flex-col gap-2 text-left"
            >
              <span
                className={cn(
                  "grid h-20 w-36 phone:w-full grid-cols-6 grid-rows-6 gap-1 rounded-xl border-2 bg-canvas p-2 transition-colors",
                  home.layout === id
                    ? "border-primary"
                    : "border-border group-hover:border-muted-foreground/40",
                )}
              >
                {(id === "side" ? shape : [...shape, ...shape]).map((s, i) => (
                  <span key={i} className={cn("rounded-[4px] bg-muted-foreground/25", s)} />
                ))}
              </span>
              <span className="text-sm">{label}</span>
            </button>
          ))}
        </div>
      </div>

      <div className="border-t py-5">
        <h3 className="mb-1 text-sm font-medium">Sezioni</h3>
        <ul>
          {/* The brief is a button above the others, whatever their order. */}
          {cards.map(({ card, shown }, i) => (
            <li key={card} className="flex items-center gap-2 border-b py-2.5 last:border-b-0">
              <div className={cn("mr-auto min-w-0", !shown && "opacity-60")}>
                <label htmlFor={`home-${card}`} className="text-sm font-medium">
                  {CARDS[card].label}
                </label>
                <p className="text-xs text-muted-foreground">{CARDS[card].hint}</p>
              </div>
              {i >= fixed && (
                <>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label={`Sposta su: ${CARDS[card].label}`}
                    disabled={i === fixed}
                    onClick={() => move(i, -1)}
                  >
                    <ArrowUp />
                  </Button>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label={`Sposta giù: ${CARDS[card].label}`}
                    disabled={i === cards.length - 1}
                    onClick={() => move(i, 1)}
                  >
                    <ArrowDown />
                  </Button>
                </>
              )}
              <Switch
                id={`home-${card}`}
                checked={shown}
                onCheckedChange={(on) =>
                  setHome({
                    cards: home.cards.map((c) => (c.card === card ? { ...c, shown: on } : c)),
                  })
                }
              />
            </li>
          ))}
        </ul>
        <Row label="In «Da leggere»" hint="Quali messaggi compaiono nel riquadro.">
          <CategoryChoice
            label="Categorie in «Da leggere»"
            value={home.unread}
            onChange={(unread) => setHome({ unread })}
          />
        </Row>
        <Row
          label="Anche i già letti"
          hint="«Da leggere» continua con gli ultimi messaggi letti."
          htmlFor="home-read"
        >
          <Switch
            id="home-read"
            checked={home.read}
            onCheckedChange={(read) => setHome({ read })}
          />
        </Row>
        <Row
          label="Anche i riquadri vuoti"
          hint="Se è spento, vedi solo quelli che hanno qualcosa dentro."
          htmlFor="home-empty"
        >
          <Switch
            id="home-empty"
            checked={home.empty}
            onCheckedChange={(empty) => setHome({ empty })}
          />
        </Row>
        <Row
          label="Lunghezza delle sezioni"
          hint="Quanti elementi al massimo. Se non ci stanno, scorri nel riquadro."
        >
          <ToggleGroup
            type="single"
            variant="outline"
            size="sm"
            value={String(home.rows)}
            onValueChange={(v) => v && setHome({ rows: Number(v) })}
          >
            {["5", "10", "15", "20", "0"].map((n) => (
              <ToggleGroupItem key={n} value={n} className={n === "0" ? "px-3" : "w-10"}>
                {n === "0" ? "Illimitata" : n}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        </Row>
      </div>

      <div className="border-t py-3">
        <Row
          label="Sfondo in tutta l'app"
          hint="Si intravede anche dietro posta, calendario e contatti."
          htmlFor="home-everywhere"
        >
          <Switch
            id="home-everywhere"
            checked={home.everywhere}
            onCheckedChange={(everywhere) => setHome({ everywhere })}
          />
        </Row>
        {home.everywhere && (
          <Row
            label="Sfoca lo sfondo"
            hint="Fuori dalla Home le forme restano morbide e non disturbano la lettura."
            htmlFor="home-blur"
          >
            <Switch
              id="home-blur"
              checked={home.blur}
              onCheckedChange={(blur) => setHome({ blur })}
            />
          </Row>
        )}
      </div>

      <WindowTones />
      <Backdrops theme="light" title="Sfondo con il tema chiaro" />
      <Backdrops theme="dark" title="Sfondo con il tema scuro" />
    </div>
  );
}

const TONES: { id: WindowTone; label: string }[] = [
  { id: "neutral", label: "Neutro" },
  { id: "soft", label: "Leggero" },
  { id: "strong", label: "Deciso" },
];

/** Whether the windows take the color of the backdrop: drawn as they would be. */
function WindowTones() {
  const { appearance, home } = useSettings();
  const { setAppearance } = useUpdateSettings();
  const theme = useEffectiveTheme();
  const moment = momentOf(useNow());
  return (
    <div data-setting="Tono delle finestre" className="border-t py-5">
      <h3 className="text-sm font-medium">Tono delle finestre</h3>
      <p className="mt-0.5 mb-3 text-xs text-muted-foreground">
        Liste, messaggi e pannelli prendono il colore dello sfondo che hai scelto.
      </p>
      <div role="radiogroup" aria-label="Tono delle finestre" className="grid grid-cols-3 gap-3">
        {TONES.map((t) => {
          const chosen = appearance.windowTone === t.id;
          return (
            <button
              key={t.id}
              type="button"
              role="radio"
              aria-checked={chosen}
              onClick={() => setAppearance({ windowTone: t.id })}
              className="group flex min-w-0 flex-col gap-1.5 text-left"
            >
              <span
                className={cn(
                  "relative block h-22 w-full overflow-hidden rounded-xl border-2 transition-colors",
                  chosen
                    ? "border-primary"
                    : "border-border group-hover:border-muted-foreground/40",
                )}
              >
                <Backdrop id={home[theme]} theme={theme} moment={moment} />
                <span className="absolute inset-x-3 inset-y-2.5 flex gap-1.5">
                  {["flex-[2]", "flex-[3]"].map((w) => (
                    <span
                      key={w}
                      data-tone-of={t.id}
                      className={cn("tone-sample flex flex-col gap-1 rounded-lg p-2", w)}
                    >
                      <span className="h-1.5 w-3/4 rounded-full bg-foreground/35" />
                      <span className="h-1.5 w-1/2 rounded-full bg-foreground/18" />
                    </span>
                  ))}
                </span>
              </span>
              <span className="text-xs">{t.label}</span>
            </button>
          );
        })}
      </div>
    </div>
  );
}

function Backdrops({ theme, title }: { theme: "light" | "dark"; title: string }) {
  const { home } = useSettings();
  const { setHome } = useUpdateSettings();
  const inUse = useEffectiveTheme() === theme;
  const moment = momentOf(useNow());
  return (
    <div className="border-t py-5">
      <h3 className="mb-3 flex items-center gap-2 text-sm font-medium">
        {title}
        {inUse && (
          <span className="rounded-full bg-selection px-2 py-0.5 text-2xs font-medium text-primary">
            In uso
          </span>
        )}
      </h3>
      <div
        role="radiogroup"
        aria-label={title}
        className="grid grid-cols-4 gap-3 phone:grid-cols-3 phone:gap-2.5"
      >
        {BACKDROPS.filter((b) => !b.only || b.only === theme).map((b) => {
          const chosen = home[theme] === b.id;
          return (
            <button
              key={b.id}
              type="button"
              role="radio"
              aria-checked={chosen}
              onClick={() => setHome({ [theme]: b.id })}
              className="group flex flex-col gap-1.5 text-left min-w-0"
            >
              <span
                className={cn(
                  "relative block h-22 w-full overflow-hidden rounded-xl border-2 transition-colors",
                  chosen
                    ? "border-primary"
                    : "border-border group-hover:border-muted-foreground/40",
                )}
              >
                <Backdrop id={b.id} theme={theme} moment={moment} />
              </span>
              <span className="text-xs">{b.name}</span>
            </button>
          );
        })}
      </div>
      {home[theme] === "sky" && (
        <p className="mt-2 text-xs text-muted-foreground">
          «Cielo» cambia colore con le ore del giorno.
        </p>
      )}
    </div>
  );
}
