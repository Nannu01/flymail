import type { Backdrop } from "@/lib/bindings";

/** What can be behind the Home, in the order it is offered. */
export const BACKDROPS: { id: Backdrop; name: string; only?: "light" | "dark" }[] = [
  { id: "sky", name: "Cielo" },
  { id: "dawn", name: "Alba" },
  { id: "lavender", name: "Lavanda" },
  { id: "mint", name: "Menta" },
  { id: "dunes", name: "Dune" },
  { id: "peaks", name: "Montagne" },
  { id: "waves", name: "Onde" },
  { id: "dots", name: "Puntini" },
  { id: "stars", name: "Stelle", only: "dark" },
  { id: "plain", name: "Tinta unita" },
];
