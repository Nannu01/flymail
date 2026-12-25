import { protocolUrl } from "@/lib/tauri";

import type { PersonCard } from "./people";

/** The picture of a contact's own card, if there is one. */
export function pictureOf(p: PersonCard): string | undefined {
  const card = p.cards.find((c) => c.hasPhoto);
  return card && protocolUrl("flymail-avatar", `contact:${card.id}`);
}
