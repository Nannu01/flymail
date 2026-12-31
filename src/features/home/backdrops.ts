import type { Backdrop } from "@/lib/bindings";

/** What can be behind the Home, in the order it is offered. */
export const BACKDROPS: { id: Backdrop; name: string; only?: "light" | "dark" }[] = [
  { id: "sky", name: "Cielo" },
  { id: "dawn", name: "Alba" },
  { id: "sunset", name: "Tramonto" },
  { id: "aurora", name: "Aurora boreale" },
  { id: "nebula", name: "Nebulosa" },
  { id: "ocean", name: "Oceano" },
  { id: "forest", name: "Bosco" },
  { id: "rose", name: "Rosa" },
  { id: "lavender", name: "Lavanda" },
  { id: "mint", name: "Menta" },
  { id: "dunes", name: "Dune" },
  { id: "peaks", name: "Montagne" },
  { id: "waves", name: "Onde" },
  { id: "contours", name: "Curve di livello" },
  { id: "prism", name: "Prisma" },
  { id: "dots", name: "Puntini" },
  { id: "stars", name: "Stelle", only: "dark" },
  { id: "plain", name: "Tinta unita" },
];

/** The hue each gives to the windows; the ones without a color of their own follow the accent. */
export const TINT: Record<Backdrop, string> = {
  sky: "235",
  dawn: "45",
  sunset: "28",
  aurora: "170",
  nebula: "310",
  ocean: "225",
  forest: "150",
  rose: "5",
  lavender: "300",
  mint: "170",
  dunes: "70",
  peaks: "255",
  waves: "var(--accent-h)",
  contours: "var(--accent-h)",
  prism: "290",
  dots: "var(--accent-h)",
  stars: "270",
  plain: "var(--accent-h)",
};
