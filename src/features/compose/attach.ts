/** Adding files to a message or a template. */
import { toast } from "sonner";

import type { DraftFile_Serialize } from "@/lib/bindings";

import { storeFile } from "./data";
import { composeError } from "./store";

export const MAX_TOTAL = 25 * 1024 * 1024;

export const totalSize = (files: DraftFile_Serialize[]) => files.reduce((s, f) => s + f.size, 0);

/** Stores the files one at a time; `add` receives each as soon as it is ready. */
export async function attach(
  files: File[],
  already: number,
  add: (f: DraftFile_Serialize) => void,
): Promise<void> {
  let total = already;
  for (const file of files) {
    total += file.size;
    if (total > MAX_TOTAL) {
      toast.error(composeError({ kind: "tooLarge" }));
      return;
    }
    try {
      add(await storeFile(file));
    } catch (e) {
      // A dropped folder looks like a file that cannot be read.
      const known = (e as { kind?: string } | undefined)?.kind;
      toast.error(known ? composeError(e) : `Non riesco a leggere ${file.name}`);
    }
  }
}
