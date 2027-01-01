/** The commander: ⌘K or Ctrl+K, then anything the app can do (docs/UI_SPEC.md §16.1). */
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { CornerDownLeft } from "lucide-react";
import { motion } from "motion/react";
import { useDeferredValue, useMemo, useRef, useState } from "react";

import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { Kbd } from "@/components/ui/kbd";
import { Veil } from "@/components/ui/veil";
import { Assistant } from "@/features/ai/assistant";
import { AiIcon } from "@/features/ai/spark";
import { calendarKeys } from "@/features/calendar/data";
import { findThread } from "@/features/mail/data";
import { listController } from "@/features/mail/list-controller";
import { useMail, type CommanderMode } from "@/features/mail/store";
import { isPhone } from "@/lib/platform";
import { useSettings } from "@/lib/settings";
import { displayKeys, keyOf, keysFor, withReplyAll } from "@/lib/shortcuts";
import { api } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import { targetThreads } from "../shell/app-actions";
import { useCommands } from "./commands";
import { MailSearch } from "./mail-search";
import { filterCommands, type CommandItem as Item } from "./match";

const KEYS: Record<string, CommanderMode> = {
  "mod+k": "commands",
  "mod+j": "ai",
  "mod+f": "search",
};

const TITLE: Record<CommanderMode, [string, string]> = {
  commands: ["Comandi", "Scrivi che cosa vuoi fare, scegli con le frecce e premi Invio."],
  ai: ["Chiedi all'AI", "Scrivi una domanda o che cosa fare, con parole tue."],
  search: [
    "Cerca nella posta",
    "Scrivi che cosa cerchi, o scegli un tipo: i messaggi compaiono subito.",
  ],
};

export function Commander() {
  const { open, text, mode } = useMail((s) => s.commander);
  const setCommander = useMail((s) => s.setCommander);
  // What to do once the window has closed and given the focus back.
  const chosen = useRef<Item | null>(null);
  const content = useRef<HTMLDivElement>(null);
  return (
    <Dialog modal={!isPhone} open={open} onOpenChange={(o) => setCommander(o)}>
      <Veil open={open} />
      <DialogContent
        ref={content}
        showCloseButton={false}
        aria-modal
        // On a phone the results need all the room there is.
        data-whole-screen={isPhone && mode === "search" ? "" : undefined}
        className={cn(
          "top-[14vh] translate-y-0 gap-0 overflow-hidden rounded-2xl p-0 shadow-float data-[state=closed]:animate-none sm:max-w-[620px]",
          // The same window, in the colors of the AI.
          mode === "ai" &&
            "ai-box shadow-[0_0_0_5px_color-mix(in_oklab,var(--ai-b)_12%,transparent),0_30px_80px_-24px_var(--ai-a)]",
          mode === "search" &&
            "phone:max-w-none phone:content-stretch border-primary/35 shadow-[0_0_0_5px_color-mix(in_oklab,var(--primary)_11%,transparent),0_30px_80px_-24px_color-mix(in_oklab,var(--primary)_60%,transparent)]",
        )}
        onKeyDown={(e) => {
          const key = keyOf(e.nativeEvent);
          const asked = KEYS[key ?? ""];
          if (!asked) return;
          e.preventDefault();
          // Once more closes it, the others change who listens.
          if (asked === mode) setCommander(false);
          else setCommander(true, "", asked);
        }}
        onFocusOutside={(e) => {
          // A modal window keeps the focus by itself. On a phone the menu that opened this one
          // gives it back to its button once gone, which would close the window: only a touch
          // outside does.
          if (!isPhone) return;
          e.preventDefault();
          content.current?.querySelector<HTMLElement>("textarea, input")?.focus();
        }}
        onCloseAutoFocus={(e) => {
          const item = chosen.current;
          chosen.current = null;
          if (!item) return;
          // The command decides where the focus goes.
          e.preventDefault();
          item.run();
        }}
      >
        <DialogTitle className="sr-only">{TITLE[mode][0]}</DialogTitle>
        <DialogDescription className="sr-only">{TITLE[mode][1]}</DialogDescription>
        {open && (
          <motion.div
            key={mode}
            initial={{ opacity: 0, scale: mode === "commands" ? 1 : 0.985 }}
            animate={{ opacity: 1, scale: 1 }}
            transition={{ duration: 0.2 }}
            className={cn("min-w-0", isPhone && mode === "search" && "h-full")}
          >
            {mode === "ai" ? (
              <Assistant
                initial={text}
                onBack={() => setCommander(true)}
                onClose={() => setCommander(false)}
              />
            ) : mode === "search" ? (
              <MailSearch
                initial={text}
                onBack={() => setCommander(true)}
                onClose={() => setCommander(false)}
              />
            ) : (
              <Palette
                initial={text}
                onChoose={(item) => {
                  // The AI answers in this same window.
                  if (item.stays) return item.run();
                  chosen.current = item;
                  setCommander(false);
                }}
              />
            )}
          </motion.div>
        )}
      </DialogContent>
    </Dialog>
  );
}

/** What the commands on top are about. */
function useContext(): string | null {
  const client = useQueryClient();
  const section = useMail((s) => s.section);
  if (section !== "mail") return null;
  const threads = targetThreads();
  if (threads.length === 0) return null;
  if (threads.length > 1) return `${threads.length} conversazioni selezionate`;
  const t = listController.current?.thread(threads[0]!) ?? findThread(client, threads[0]!);
  return t?.subject ?? "Conversazione aperta";
}

function Palette({ initial, onChoose }: { initial: string; onChoose: (i: Item) => void }) {
  const [text, setText] = useState(initial);
  const query = useDeferredValue(text);
  const { shortcuts, compose } = useSettings();
  const custom = withReplyAll(shortcuts.custom, compose.replyAll);
  const context = useContext();
  const { data: events } = useQuery({
    queryKey: calendarKeys.search(query.trim()),
    queryFn: () => api.calendar.search(query.trim()),
    enabled: query.trim().length > 1,
    placeholderData: keepPreviousData,
  });
  const { groups, found } = useCommands(query, events ?? []);
  const shown = useMemo(() => [...filterCommands(groups, query), ...found], [groups, found, query]);
  // The first result, until the user moves to another.
  const [picked, setPicked] = useState<{ query: string; id: string } | null>(null);
  const first = shown[0]?.items[0]?.id ?? "";
  const value =
    picked?.query === query && shown.some((g) => g.items.some((i) => i.id === picked.id))
      ? picked.id
      : first;

  return (
    <Command
      shouldFilter={false}
      loop
      value={value}
      onValueChange={(id) => setPicked({ query, id })}
      className="rounded-none bg-transparent [&_[data-slot=command-input-wrapper]]:h-13 [&_[data-slot=command-input-wrapper]]:px-4 [&_[data-slot=command-input]]:text-base"
    >
      {context && (
        <div className="flex px-4 pt-3">
          <span className="max-w-full truncate rounded-md bg-selection px-2 py-0.5 text-xs font-medium">
            {context}
          </span>
        </div>
      )}
      <CommandInput
        autoFocus
        value={text}
        onValueChange={setText}
        placeholder="Che cosa vuoi fare? Cerca comandi, cartelle, persone…"
      />
      <CommandList className="max-h-[min(420px,56vh)] p-1.5">
        <CommandEmpty>Nessun comando corrisponde.</CommandEmpty>
        {shown.map((g) => (
          <CommandGroup key={g.heading} heading={g.heading}>
            {g.items.map((i) => {
              const Icon = i.icon;
              const key = i.shortcut && keysFor(i.shortcut, custom)[0];
              return (
                <CommandItem
                  key={i.id}
                  value={i.id}
                  onSelect={() => onChoose(i)}
                  className={cn(
                    "h-10 gap-3 rounded-lg px-2.5 data-[selected=true]:bg-selection",
                    i.magic &&
                      "ai-soft h-11 data-[selected=true]:ring-1 data-[selected=true]:ring-ai/50",
                  )}
                >
                  <span className="flex size-6 shrink-0 items-center justify-center">
                    {i.visual ??
                      (Icon &&
                        (i.magic ? (
                          <AiIcon icon={Icon} className="size-5" />
                        ) : (
                          <Icon className="size-[18px]" strokeWidth={1.75} />
                        )))}
                  </span>
                  <span className={cn("min-w-0 truncate", i.magic && "ai-text font-semibold")}>
                    {i.label}
                  </span>
                  {i.hint && (
                    <span className="ml-auto max-w-[45%] shrink-0 truncate text-xs text-muted-foreground">
                      {i.hint}
                    </span>
                  )}
                  {key && (
                    <span className={i.hint ? "flex gap-1" : "ml-auto flex gap-1"}>
                      {key.split(" ").map((k) => (
                        <Kbd key={k}>{displayKeys(k)}</Kbd>
                      ))}
                    </span>
                  )}
                </CommandItem>
              );
            })}
          </CommandGroup>
        ))}
      </CommandList>
      <footer className="flex items-center gap-4 phone:hidden border-t px-4 py-2 text-2xs text-muted-foreground">
        <span className="flex items-center gap-1.5">
          <Kbd>↑</Kbd>
          <Kbd>↓</Kbd> scegli
        </span>
        <span className="flex items-center gap-1.5">
          <Kbd>
            <CornerDownLeft className="size-3" />
          </Kbd>
          esegui
        </span>
        <span className="flex items-center gap-1.5">
          <Kbd>Esc</Kbd> chiudi
        </span>
      </footer>
    </Command>
  );
}
