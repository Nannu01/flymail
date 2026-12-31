/** The filters of the search one can press: first what one thinks of, then the single kinds. */
import { ChevronDown, LayoutGrid, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useState } from "react";

import { GROUPS, KINDS, kindToken, useKinds, type Group } from "@/features/ai/found-data";
import { KindBadge } from "@/features/ai/kind-badge";
import { QUICK } from "@/features/mail/search-tokens";
import { cn } from "@/lib/utils";

const ROW =
  "[mask-image:linear-gradient(to_right,black_calc(100%-3rem),transparent)] overflow-x-auto pr-12 [scrollbar-width:none]";

export function SearchFilters({
  tokens,
  roomy,
  onPress,
}: {
  tokens: string[];
  /** Nothing is being looked for yet: everything is in sight. */
  roomy: boolean;
  onPress: (token: string) => void;
}) {
  const counts = useKinds();
  const [all, setAll] = useState(false);
  const inside = (g: Group) =>
    tokens.includes(g.token) || g.kinds.some((k) => tokens.includes(kindToken(k)));
  const open = GROUPS.find(inside);
  const groups = GROUPS.flatMap((g) => {
    const count = counts.groups.find((c) => c.group === g.id)?.count ?? 0;
    return count > 0 || inside(g) || all ? [{ ...g, count }] : [];
  })
    // The one in use stays in sight.
    .sort((a, b) => (roomy ? 0 : Number(inside(b)) - Number(inside(a))));
  const many = (kind: Group["kinds"][number]) =>
    counts.kinds.find((c) => c.kind === kind)?.count ?? 0;
  const kindPill = (kind: Group["kinds"][number]) => (
    <Pill
      key={kind}
      small
      label={KINDS[kind].many}
      hue={KINDS[kind].hue}
      icon={<KindBadge kind={kind} className="size-5 rounded-full" />}
      count={many(kind)}
      pressed={tokens.includes(kindToken(kind))}
      onPress={() => onPress(kindToken(kind))}
    />
  );
  // One alone would say nothing more than its group.
  const within = open?.kinds.filter((k) => many(k) > 0 || tokens.includes(kindToken(k))) ?? [];

  return (
    <div aria-label="Filtri" className="flex shrink-0 flex-col gap-2 border-b pb-3">
      <div className={cn("flex gap-1.5 px-4", roomy ? "flex-wrap" : ROW)}>
        {groups.map((g) => (
          <Pill
            key={g.id}
            label={g.label}
            hue={g.hue}
            icon={<KindBadge look={g} className="size-5 rounded-full" />}
            count={g.count}
            pressed={inside(g)}
            onPress={() => {
              // From a kind back to its whole group, and then out of it.
              const kind = g.kinds.find((k) => tokens.includes(kindToken(k)));
              onPress(kind ? kindToken(kind) : g.token);
            }}
          />
        ))}
        <button
          type="button"
          aria-expanded={all}
          onClick={() => setAll(!all)}
          className="flex h-7.5 shrink-0 items-center gap-1.5 rounded-full px-2.5 text-xs font-medium whitespace-nowrap text-muted-foreground outline-none hover:bg-hover hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/40 phone:h-9.5"
        >
          <LayoutGrid className="size-3.5" />
          {all ? "Meno categorie" : "Tutte le categorie"}
          <ChevronDown className={cn("size-3.5 transition-transform", all && "rotate-180")} />
        </button>
      </div>
      <AnimatePresence initial={false}>
        {all ? (
          <motion.div
            key="all"
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ duration: 0.2, ease: "easeOut" }}
            className="overflow-hidden"
          >
            <div className="flex max-h-[min(19rem,38vh)] flex-col gap-2 overflow-y-auto px-4 pt-0.5">
              {GROUPS.map((g) => (
                <div
                  key={g.id}
                  role="group"
                  aria-label={g.label}
                  className="grid grid-cols-[6.5rem_1fr] items-start gap-2 phone:grid-cols-1 phone:gap-1.5"
                >
                  <span className="pt-1.5 text-xs text-muted-foreground phone:pt-1">{g.label}</span>
                  <div className="flex flex-wrap gap-1.5">{g.kinds.map(kindPill)}</div>
                </div>
              ))}
            </div>
          </motion.div>
        ) : (
          open &&
          within.length > 1 && (
            <motion.div
              key={open.id}
              role="group"
              aria-label={open.label}
              initial={{ height: 0, opacity: 0 }}
              animate={{ height: "auto", opacity: 1 }}
              exit={{ height: 0, opacity: 0 }}
              transition={{ duration: 0.18, ease: "easeOut" }}
              className="overflow-hidden"
            >
              <div className={cn("flex gap-1.5 px-4", ROW)}>{within.map(kindPill)}</div>
            </motion.div>
          )
        )}
      </AnimatePresence>
      <div className={cn("flex gap-1.5 px-4", roomy ? "flex-wrap" : ROW)}>
        {QUICK.map(({ token, label, icon: Icon }) => (
          <Pill
            key={token}
            label={label}
            icon={<Icon className="size-3.5 text-primary" strokeWidth={2} />}
            pressed={tokens.includes(token)}
            onPress={() => onPress(token)}
          />
        ))}
      </div>
    </div>
  );
}

function Pill({
  label,
  icon,
  hue,
  count,
  pressed,
  small = false,
  onPress,
}: {
  label: string;
  icon: React.ReactNode;
  hue?: number;
  count?: number;
  pressed: boolean;
  /** One of a group. */
  small?: boolean;
  onPress: () => void;
}) {
  return (
    <button
      type="button"
      aria-pressed={pressed}
      onClick={onPress}
      style={hue === undefined ? undefined : ({ "--kind": hue } as React.CSSProperties)}
      className={cn(
        "flex h-7.5 shrink-0 items-center gap-1.5 rounded-full border bg-island/70 pr-3 text-xs font-medium whitespace-nowrap transition-[scale,background-color,border-color] outline-none hover:bg-hover focus-visible:ring-2 focus-visible:ring-ring/40 active:scale-[0.97] phone:h-9.5",
        hue === undefined ? "pl-2.5" : "pl-1",
        small && "h-7 phone:h-8.5",
        count === 0 && !pressed && "opacity-55",
        pressed &&
          (hue === undefined
            ? "border-primary/50 bg-primary/12 hover:bg-primary/16"
            : "border-[oklch(0.6_0.15_var(--kind)/0.6)] bg-[oklch(0.6_0.15_var(--kind)/0.18)] hover:bg-[oklch(0.6_0.15_var(--kind)/0.24)]"),
      )}
    >
      {icon}
      {label}
      {count !== undefined && count > 0 && !pressed && (
        <span className="font-normal text-muted-foreground tabular">{count}</span>
      )}
      {pressed && <X className="-mr-1 size-3 text-muted-foreground" />}
    </button>
  );
}
