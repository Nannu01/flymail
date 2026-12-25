import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { useSettings, useUpdateSettings } from "@/lib/settings";

import { Row } from "./row";

export function GeneralSection() {
  const { general } = useSettings();
  const { setGeneral } = useUpdateSettings();
  return (
    <div>
      <Row label="All'avvio mostra" hint="La Home riassume la giornata prima di aprire la posta.">
        <Select
          value={general.start}
          onValueChange={(v) => setGeneral({ start: v as typeof general.start })}
        >
          <SelectTrigger className="w-44" aria-label="All'avvio mostra">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="inbox">Posta in arrivo</SelectItem>
            <SelectItem value="home">Home</SelectItem>
          </SelectContent>
        </Select>
      </Row>
      <Row label="Home nella barra laterale" htmlFor="show-home">
        <Switch
          id="show-home"
          checked={general.showHome}
          onCheckedChange={(showHome) => setGeneral({ showHome })}
        />
      </Row>
    </div>
  );
}
