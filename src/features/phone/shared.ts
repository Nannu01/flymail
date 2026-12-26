/** "Condividi" in another app: text and files become a new message. */
import { useEffect } from "react";
import { toast } from "sonner";

import { startCompose } from "@/features/compose/store";
import { escapeHtml } from "@/features/compose/templates";
import type { DraftFile_Serialize } from "@/lib/bindings";
import { mustListen } from "@/lib/ready";
import { api, isTauri } from "@/lib/tauri";

type Shared = {
  subject: string;
  text: string;
  files: { path: string; name: string; mime: string }[];
};

export async function composeShared({ subject, text, files }: Shared): Promise<void> {
  const attachments: DraftFile_Serialize[] = [];
  const refused: string[] = [];
  for (const f of files) {
    try {
      attachments.push(await api.phone.takeShared(f.path, f.name, f.mime));
    } catch {
      refused.push(f.name);
    }
  }
  if (refused.length > 0) toast.error(`Non allegato: ${refused.join(", ")}`);
  await startCompose({
    patch: {
      ...(subject && { subject }),
      ...(text && {
        bodyHtml: text
          .split(/\r?\n/)
          .map((line) => `<p>${escapeHtml(line)}</p>`)
          .join(""),
      }),
      ...(attachments.length > 0 && { attachments }),
    },
  });
}

export function useShared() {
  useEffect(() => {
    if (!isTauri) return;
    let stop: (() => void) | undefined;
    let gone = false;
    mustListen(
      import("@tauri-apps/api/event")
        .then(({ listen }) =>
          listen<Shared>("compose-shared", ({ payload }) => void composeShared(payload)),
        )
        .then((unlisten) => {
          if (gone) unlisten();
          else stop = unlisten;
        }),
    );
    return () => {
      gone = true;
      stop?.();
    };
  }, []);
}
