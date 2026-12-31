import { useQueryClient } from "@tanstack/react-query";
import { useMemo } from "react";

import { useEvents } from "@/features/calendar/data";
import { useNow } from "@/features/calendar/now";
import { addDays, dayText, startOfDay, timeText } from "@/features/calendar/time";
import {
  findThread,
  useCategoryCounts,
  useCategoryThreads,
  useFolders,
} from "@/features/mail/data";
import type { Category } from "@/features/mail/types";

import { ideasFor, type Idea } from "./ideas";

const PEOPLE: Category[] = ["people"];

/** `asked`: what the user asked before. */
export function useIdeas(section: string, open: number[], asked: string[]): Idea[] {
  const client = useQueryClient();
  const now = useNow();
  const inbox = useFolders().find((f) => f.key === "all:inbox");
  const counts = useCategoryCounts(inbox);
  const people = useCategoryThreads(inbox, PEOPLE, "unread", 3);
  const today = startOfDay(now).getTime();
  const { events } = useEvents(new Date(today), addDays(new Date(today), 2));
  return useMemo(() => {
    const threads = open.flatMap((id) => {
      const t = findThread(client, id);
      return t
        ? [
            {
              from: t.participants[0]?.name ?? "",
              subject: t.subject,
              person: t.category === "people",
              invite: t.hasInvite,
            },
          ]
        : [];
    });
    const next = events
      .filter((e) => !e.allDay && e.start > now && e.summary)
      .sort((a, b) => a.start - b.start)[0];
    return ideasFor({
      section,
      threads,
      waiting: people.map((t) => ({ from: t.participants[0]?.name ?? "", subject: t.subject })),
      newsletters: counts.get("newsletters")?.unread ?? 0,
      notifications: counts.get("notifications")?.unread ?? 0,
      next: next
        ? {
            title: next.summary,
            when: `${dayText(new Date(next.start), new Date(now)).toLowerCase()} alle ${timeText(next.start)}`,
            guests: false,
          }
        : null,
      asked,
    });
  }, [client, section, open, people, counts, events, now, asked]);
}
