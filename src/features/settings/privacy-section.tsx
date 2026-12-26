/** Settings → Privacy (docs/SECURITY.md §4): remote images and sender pictures. */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Trash2 } from "lucide-react";
import { useEffect, useRef } from "react";
import { toast } from "sonner";

import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { mailKeys } from "@/features/mail/data";
import { useSettings, useUpdateSettings } from "@/lib/settings";
import type { AvatarSources, Privacy } from "@/lib/settings-model";
import { api } from "@/lib/tauri";

import { Row } from "./row";
import { Toggle } from "./toggle";

const SOURCES: { key: keyof AvatarSources; label: string; hint: string }[] = [
  {
    key: "gravatar",
    label: "Gravatar",
    hint: "Riceve un codice ricavato dall'indirizzo di chi ti scrive e il tuo indirizzo IP.",
  },
  {
    key: "libravatar",
    label: "Libravatar",
    hint: "Come Gravatar, ma libero: alcuni domini hanno un server proprio.",
  },
  {
    key: "bimi",
    label: "Loghi BIMI",
    hint: "Il logo che aziende e servizi pubblicano per la posta. Il loro sito vede il tuo indirizzo IP.",
  },
  {
    key: "favicon",
    label: "Icone dei siti",
    hint: "L'icona del sito di aziende e servizi. Il sito vede il tuo indirizzo IP.",
  },
];

export function PrivacySection() {
  const { privacy } = useSettings();
  const { setPrivacy } = useUpdateSettings();
  const client = useQueryClient();

  // Open messages were rewritten for the old choice: load their bodies again once it is saved.
  const choice = `${privacy.remoteImages}:${privacy.blockTrackers}`;
  const previous = useRef(choice);
  useEffect(() => {
    if (previous.current === choice) return;
    previous.current = choice;
    const timer = setTimeout(
      () => void client.invalidateQueries({ queryKey: ["mail", "body"] }),
      300,
    );
    return () => clearTimeout(timer);
  }, [choice, client]);

  return (
    <div className="flex flex-col gap-8">
      <div>
        <Row
          label="Immagini remote nei messaggi"
          hint="Caricarle fa sapere al mittente che hai aperto il messaggio."
        >
          <Select
            value={privacy.remoteImages}
            onValueChange={(v) => setPrivacy({ remoteImages: v as Privacy["remoteImages"] })}
          >
            <SelectTrigger className="w-44" aria-label="Immagini remote nei messaggi">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="ask">Chiedi ogni volta</SelectItem>
              <SelectItem value="allow">Carica sempre</SelectItem>
              <SelectItem value="block">Non caricare mai</SelectItem>
            </SelectContent>
          </Select>
        </Row>
        <Toggle
          label="Blocca i tracciatori"
          hint="Lascia fuori le immagini invisibili che servono solo a sapere chi legge. Se lo spegni, dove le immagini sono consentite si carica tutto."
          checked={privacy.blockTrackers}
          onChange={(blockTrackers) => setPrivacy({ blockTrackers })}
        />
        <Toggle
          label="Link senza tracciamento"
          hint="Toglie dai link dei messaggi le parti che dicono chi ha cliccato, come utm_source."
          checked={privacy.cleanLinks}
          onChange={(cleanLinks) => setPrivacy({ cleanLinks })}
        />
        <AllowedSenders />
      </div>

      <div>
        <h3 className="text-sm font-medium">Immagini dei mittenti</h3>
        <p className="mt-0.5 mb-1 text-xs text-muted-foreground">
          Le cerca Flymail, senza cookie, solo per chi vedi nell'elenco e mai per lo spam. Se le
          spegni tutte restano le iniziali e non parte nessuna richiesta.
        </p>
        {SOURCES.map(({ key, label, hint }) => (
          <Row key={key} label={label} hint={hint} htmlFor={`avatar-${key}`}>
            <Switch
              id={`avatar-${key}`}
              checked={privacy.avatars[key]}
              onCheckedChange={(on) => setPrivacy({ avatars: { ...privacy.avatars, [key]: on } })}
            />
          </Row>
        ))}
      </div>
    </div>
  );
}

/** "Sempre da questo mittente" can be undone here. */
function AllowedSenders() {
  const client = useQueryClient();
  const { data = [] } = useQuery({
    queryKey: mailKeys.imagesAllowed,
    queryFn: api.mail.imagesAllowed,
  });
  if (data.length === 0) return null;
  const remove = async (id: number) => {
    try {
      await api.mail.removeImagesAllowed(id);
      await client.invalidateQueries({ queryKey: mailKeys.imagesAllowed });
      await client.invalidateQueries({ queryKey: ["mail", "body"] });
    } catch {
      toast.error("Modifica non salvata");
    }
  };
  return (
    <div className="pt-3">
      <p className="mb-2 text-xs text-muted-foreground">Immagini sempre caricate per:</p>
      <ul className="divide-y rounded-[10px] border">
        {data.map((a) => (
          <li key={a.id} className="flex items-center gap-3 py-1 pr-1.5 pl-3 text-sm">
            <span className="min-w-0 flex-1 truncate">
              {a.scope === "domain" ? `Tutti da @${a.value}` : a.value}
            </span>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={`Togli ${a.value}`}
              className="text-muted-foreground hover:text-destructive"
              onClick={() => void remove(a.id)}
            >
              <Trash2 />
            </Button>
          </li>
        ))}
      </ul>
    </div>
  );
}
