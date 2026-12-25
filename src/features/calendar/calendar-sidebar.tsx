/** The calendar's part of the sidebar: a small month and the calendars (docs/UI_SPEC.md §10). */
import { Check, ChevronLeft, ChevronRight, Lock, Palette } from "lucide-react";
import { useQueryClient } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { toast } from "sonner";

import { AccountBubble } from "@/components/mail/account-mark";
import { Button } from "@/components/ui/button";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuTrigger,
} from "@/components/ui/context-menu";
import type { Calendar_Serialize } from "@/lib/bindings";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { calendarKeys, useCalendars, useEvents, type Calendar } from "./data";
import { periodOf } from "./navigate";
import { useNow } from "./now";
import { useCalendar } from "./store";
import { addMonths, dayText, monthName, monthWeeks, sameDay, touches } from "./time";

const LETTER = new Intl.DateTimeFormat("it-IT", { weekday: "narrow" });

export function CalendarSidebar() {
  return (
    <div className="flex flex-col gap-4 pt-1">
      <MiniMonth />
      <CalendarList />
    </div>
  );
}

function MiniMonth() {
  const prefs = useSettings().calendar;
  const { setCalendar } = useUpdateSettings();
  const day = useCalendar((s) => s.day);
  const setDay = useCalendar((s) => s.setDay);
  // The month being browsed, until another day is chosen.
  const [browsed, setBrowsed] = useState<{ from: Date; month: Date } | null>(null);
  const month = browsed && browsed.from === day ? browsed.month : day;
  const weeks = useMemo(() => monthWeeks(month, prefs.weekStart), [month, prefs.weekStart]);
  const { events } = useEvents(weeks[0]![0]!, weeks.at(-1)!.at(-1)!);
  const now = useNow();
  const shown = periodOf(prefs.view, day, prefs);
  const inView = (d: Date) =>
    prefs.view !== "month" && prefs.view !== "agenda" && shown.some((s) => sameDay(s, d));
  const browse = (n: number) => setBrowsed({ from: day, month: addMonths(month, n) });
  return (
    <div className="px-1">
      <div className="flex items-center pb-1">
        <span className="mr-auto px-1 text-xs font-medium">{monthName(month)}</span>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label="Mese precedente"
          onClick={() => browse(-1)}
        >
          <ChevronLeft />
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label="Mese successivo"
          onClick={() => browse(1)}
        >
          <ChevronRight />
        </Button>
      </div>
      <div className="grid grid-cols-7 text-center">
        {weeks[0]!.map((d) => (
          <span key={d.getDay()} className="pb-0.5 text-[10px] text-muted-foreground uppercase">
            {LETTER.format(d)}
          </span>
        ))}
        {weeks.flat().map((d) => {
          const today = sameDay(d, now);
          const chosen = sameDay(d, day);
          return (
            <button
              key={d.getTime()}
              type="button"
              aria-label={dayText(d)}
              aria-current={chosen ? "date" : undefined}
              onClick={() => setDay(d)}
              onDoubleClick={() => setCalendar({ view: "day" })}
              className={cn("relative py-px", inView(d) && "bg-selection/60")}
            >
              <span
                className={cn(
                  "mx-auto flex size-6 items-center justify-center rounded-full text-2xs tabular hover:bg-hover",
                  d.getMonth() !== month.getMonth() && "text-muted-foreground/60",
                  chosen && "bg-selection font-semibold",
                  today && "bg-primary font-semibold text-primary-foreground hover:bg-primary",
                )}
              >
                {d.getDate()}
              </span>
              {!today && events.some((e) => touches(e, d)) && (
                <span className="absolute bottom-0.5 left-1/2 size-[3px] -translate-x-1/2 rounded-full bg-muted-foreground" />
              )}
            </button>
          );
        })}
      </div>
    </div>
  );
}

function CalendarList() {
  const { calendars, isLoading } = useCalendars();
  const accounts = [...new Map(calendars.map((c) => [c.accountId, c.account])).entries()];
  if (calendars.length === 0)
    return isLoading ? null : (
      <p className="px-2 text-xs text-muted-foreground">
        Qui compariranno i calendari degli account Google e iCloud. Per un account IMAP puoi
        indicare il server dei calendari nelle impostazioni dell'account.
      </p>
    );
  return (
    <div className="flex flex-col gap-3">
      {accounts.map(([id, account]) => (
        <div key={id}>
          {account && (
            <div className="flex h-7 items-center gap-2 px-2 text-xs font-medium text-muted-foreground">
              <AccountBubble account={account} size={18} />
              <span className="truncate">{account.label}</span>
            </div>
          )}
          {calendars
            .filter((c) => c.accountId === id)
            .map((c) => (
              <CalendarItem key={c.id} calendar={c} />
            ))}
        </div>
      ))}
    </div>
  );
}

const COLORS = [
  "#d93f3c",
  "#e0703a",
  "#e0a800",
  "#7cb342",
  "#33a06f",
  "#1fa6b8",
  "#3f7fe0",
  "#5b57d6",
  "#9a55d8",
  "#d6549b",
  "#8a6d5a",
  "#7a8391",
];

function CalendarItem({ calendar: c }: { calendar: Calendar }) {
  const client = useQueryClient();
  const change = async (visible: boolean, color: string | null) => {
    client.setQueryData<Calendar_Serialize[]>(calendarKeys.list, (old) =>
      old?.map((x) => (x.id === c.id ? { ...x, visible, color: color ?? x.color } : x)),
    );
    try {
      await api.calendar.set(c.id, visible, color);
    } catch {
      toast.error("Non è stato possibile cambiare il calendario");
    }
    void client.invalidateQueries({ queryKey: calendarKeys.all });
  };
  return (
    <ContextMenu>
      <ContextMenuTrigger asChild>
        <button
          type="button"
          role="checkbox"
          aria-checked={c.visible}
          title={c.readOnly ? `${c.name} (sola lettura)` : c.name}
          onClick={() => void change(!c.visible, null)}
          className="flex h-7 w-full items-center gap-2.5 rounded-lg pr-2 pl-3 text-left text-sm text-foreground/85 hover:bg-hover"
        >
          <span
            aria-hidden
            className="flex size-4 shrink-0 items-center justify-center rounded-[5px] border-[1.5px]"
            style={{ borderColor: c.color, background: c.visible ? c.color : "transparent" }}
          >
            {c.visible && <Check className="size-3 text-white" strokeWidth={3} />}
          </span>
          <span className={cn("min-w-0 flex-1 truncate", !c.visible && "text-muted-foreground")}>
            {c.name}
          </span>
          {c.readOnly && <Lock className="size-3 text-muted-foreground" />}
        </button>
      </ContextMenuTrigger>
      <ContextMenuContent>
        <div className="flex items-center gap-2 px-2 pt-1.5 text-xs text-muted-foreground">
          <Palette className="size-3.5" /> Colore
        </div>
        <div className="grid grid-cols-6 gap-1.5 p-2">
          {COLORS.map((color) => (
            <ContextMenuItem
              key={color}
              aria-label={`Colore ${color}`}
              className="size-6 justify-center rounded-full p-0"
              style={{ background: color }}
              onSelect={() => void change(c.visible, color)}
            >
              {c.ownColor?.toLowerCase() === color && <Check className="size-3.5 text-white" />}
            </ContextMenuItem>
          ))}
        </div>
      </ContextMenuContent>
    </ContextMenu>
  );
}
