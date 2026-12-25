/** Pictures in the text of a message. */
import type { Editor } from "@tiptap/core";
import { toast } from "sonner";

import { readFile } from "@/lib/files";

/** Wider pictures only make the message heavier. */
const MAX_IMAGE_WIDTH = 1600;

async function imageUrl(file: File): Promise<string> {
  const url = await readFile(file);
  if (file.type === "image/gif" || file.type === "image/svg+xml") return url;
  const image = new Image();
  image.src = url;
  await image.decode();
  if (image.naturalWidth <= MAX_IMAGE_WIDTH) return url;
  const canvas = document.createElement("canvas");
  canvas.width = MAX_IMAGE_WIDTH;
  canvas.height = Math.round((image.naturalHeight * MAX_IMAGE_WIDTH) / image.naturalWidth);
  canvas.getContext("2d")?.drawImage(image, 0, 0, canvas.width, canvas.height);
  return canvas.toDataURL(file.type === "image/png" ? "image/png" : "image/jpeg", 0.88);
}

/** Puts pictures in the text (they leave as inline attachments). */
export async function insertImages(editor: Editor, files: File[]) {
  for (const file of files) {
    try {
      editor
        .chain()
        .focus()
        .setImage({ src: await imageUrl(file), alt: file.name })
        .run();
    } catch {
      toast.error(`Non riesco a leggere l'immagine ${file.name}`);
    }
  }
}
