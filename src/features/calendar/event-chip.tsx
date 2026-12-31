/** An event of the month, of the all-day strip, or among the hours. */
import { Video } from "lucide-react";

import { isPhone } from "@/lib/platform";
import { cn } from "@/lib/utils";

import type { Calendar, Occurrence } from "./data";
import { crossesDays, dayTimeText, daysOf, edgeTimes, isLong, timeText } from "./time";

/** How an event looks: solid if sure, outlined if the user has not answered yet. */
function eventStyle(e: Occurrence, color: string, solid = false): React.CSSProperties {
  const open = e.myAnswer === "needsAction";
  const maybe = e.myAnswer === "tentative" || e.status === "tentative";
  const tint = `color-mix(in oklab, ${color} ${solid ? 26 : 18}%, var(--island))`;
  return {
    "--event": color,
    background: open
      ? "var(--island)"
      : maybe
        ? `repeating-linear-gradient(-45deg, ${tint} 0 6px, color-mix(in oklab, ${color} 8%, var(--island)) 6px 12px)`
        : tint,
    boxShadow: open ? `inset 0 0 0 1px ${color}` : undefined,
  } as React.CSSProperties;
}

function eventLabel(e: Occurrence, day?: Date): string {
  const when =
    day || crossesDays(e) ? dayTimeText(e, day ?? daysOf(e)[0]).toLowerCase() : timeText(e.start);
  return `${e.summary || "Senza titolo"}, ${e.allDay ? "tutto il giorno" : when}`;
}

type Props = React.ComponentProps<"button"> & {
  event: Occurrence;
  calendar: Calendar | undefined;
  past: boolean;
};

/**
 * One line: a bar for what lasts days or goes past midnight, a dot and the time for the others.
 * `from` and `to` are the days it covers here: a bar says its hours only at its own ends.
 */
export function EventLine({
  event: e,
  calendar,
  past,
  from,
  to,
  className,
  style,
  ...props
}: Props & { from?: Date; to?: Date }) {
  const color = calendar?.color ?? "var(--muted-foreground)";
  // A day of the month is as wide as a finger: there is room for the name only.
  const bar = isPhone || isLong(e) || crossesDays(e);
  const edges = from && to ? edgeTimes(e, from, to) : null;
  return (
    <button
      {...props}
      type="button"
      data-event
      aria-label={eventLabel(e)}
      className={cn(
        "flex h-5.5 w-full min-w-0 touch-none items-center gap-1.5 overflow-hidden rounded-md px-1.5 text-left text-xs outline-none phone:h-4.5 phone:touch-auto phone:rounded-sm phone:px-1 phone:text-[10px] focus-visible:ring-2 focus-visible:ring-ring",
        bar ? "font-medium" : "hover:bg-hover",
        past && "opacity-60",
        e.myAnswer === "declined" && "line-through opacity-60",
        className,
      )}
      style={{ ...(bar ? eventStyle(e, color, true) : {}), ...style }}
    >
      {edges?.start && <EdgeTime>{edges.start}</EdgeTime>}
      {!bar && (
        <span
          aria-hidden
          className="size-1.5 shrink-0 rounded-full"
          style={
            e.myAnswer === "needsAction"
              ? { boxShadow: `inset 0 0 0 1.5px ${color}` }
              : { background: color }
          }
        />
      )}
      <span className="min-w-0 flex-1 truncate">{e.summary || "Senza titolo"}</span>
      {!bar && (
        <span className="shrink-0 text-2xs text-muted-foreground tabular">{timeText(e.start)}</span>
      )}
      {edges?.end && <EdgeTime>{edges.end}</EdgeTime>}
    </button>
  );
}

function EdgeTime({ children }: { children: React.ReactNode }) {
  return (
    <span className="shrink-0 text-2xs font-normal text-muted-foreground tabular">{children}</span>
  );
}

/** A block among the hours of `day`; `height` in pixels decides how much it says. */
export function EventBlock({
  event: e,
  calendar,
  past,
  day,
  height,
  className,
  style,
  children,
  ...props
}: Props & { day: Date; height: number }) {
  const color = calendar?.color ?? "var(--muted-foreground)";
  const small = height < 34;
  // Where it goes on after midnight the start is of no use.
  const goesOn = daysOf(e)[0] < day;
  return (
    <button
      {...props}
      type="button"
      data-event
      aria-label={eventLabel(e, day)}
      className={cn(
        "absolute flex touch-none overflow-hidden rounded-md pl-2 text-left text-xs outline-none phone:[container-type:inline-size] phone:touch-auto phone:pl-1.5 before:absolute before:inset-y-0 before:left-0 before:w-[3px] before:bg-(--event) focus-visible:ring-2 focus-visible:ring-ring",
        small ? "items-center gap-1.5" : "flex-col py-1",
        past && "opacity-65",
        e.myAnswer === "declined" && "line-through opacity-60",
        className,
      )}
      style={{ ...eventStyle(e, color), height, ...style }}
    >
      <span
        className={cn(
          "min-w-0 pr-1.5 leading-4 font-medium phone:@max-[5rem]:pr-0.5 phone:@max-[5rem]:text-[10px] phone:@max-[5rem]:leading-3.5",
          small
            ? "truncate"
            : // Two lines and the time need 56 pixels.
              cn(
                "break-words phone:@max-[5rem]:line-clamp-4",
                height < 56 ? "line-clamp-1" : "line-clamp-2",
              ),
        )}
      >
        {e.summary || "Senza titolo"}
      </span>
      <span
        className={cn(
          "flex min-w-0 items-center gap-1 truncate pr-1.5 text-2xs leading-4 text-muted-foreground tabular phone:@max-[5rem]:hidden",
          // Beside the name there is no room for it.
          small && "phone:@max-[7rem]:hidden",
        )}
      >
        <span className="truncate">
          {small && !goesOn ? timeText(e.start) : dayTimeText(e, day)}
        </span>
        {e.conferenceUrl && <Video className="size-3 shrink-0 phone:@max-[7rem]:hidden" />}
      </span>
      {height > 66 && e.location && (
        <span className="truncate pr-1.5 text-2xs text-muted-foreground phone:@max-[5rem]:hidden">
          {e.location}
        </span>
      )}
      {children}
    </button>
  );
}
