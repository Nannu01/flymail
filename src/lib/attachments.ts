/**
 * Attachment kinds, icons and colors (docs/UI_SPEC.md §6). The kind is decided by the backend
 * from the real content in later phases; here we map MIME type and extension.
 */
import {
  CalendarDays,
  Contact,
  File,
  FileArchive,
  FileAudio,
  FileCode,
  FileImage,
  FileLock,
  FileSpreadsheet,
  FileText,
  FileType,
  FileVideo,
  FileWarning,
  Presentation,
  type LucideIcon,
} from "lucide-react";

export type AttachmentKind =
  | "pdf"
  | "document"
  | "spreadsheet"
  | "presentation"
  | "image"
  | "video"
  | "audio"
  | "archive"
  | "code"
  | "text"
  | "calendar"
  | "contact"
  | "signed"
  | "executable"
  | "other";

type KindInfo = { label: string; icon: LucideIcon; hue: number | null; chroma?: number };

export const KIND_INFO: Record<AttachmentKind, KindInfo> = {
  pdf: { label: "PDF", icon: FileText, hue: 25 },
  document: { label: "Documento", icon: FileText, hue: 255 },
  spreadsheet: { label: "Foglio di calcolo", icon: FileSpreadsheet, hue: 150 },
  presentation: { label: "Presentazione", icon: Presentation, hue: 50 },
  image: { label: "Immagine", icon: FileImage, hue: 305 },
  video: { label: "Video", icon: FileVideo, hue: 330 },
  audio: { label: "Audio", icon: FileAudio, hue: 0 },
  archive: { label: "Archivio", icon: FileArchive, hue: 75 },
  code: { label: "Codice", icon: FileCode, hue: 195 },
  text: { label: "Testo", icon: FileType, hue: 240, chroma: 0.03 },
  calendar: { label: "Calendario", icon: CalendarDays, hue: null },
  contact: { label: "Contatto", icon: Contact, hue: null },
  signed: { label: "Firmato", icon: FileLock, hue: 265, chroma: 0.02 },
  executable: { label: "Eseguibile", icon: FileWarning, hue: 25 },
  other: { label: "File", icon: File, hue: 265, chroma: 0.01 },
};

const BY_EXTENSION: Record<string, AttachmentKind> = {};
const add = (kind: AttachmentKind, exts: string) =>
  exts.split(" ").forEach((e) => (BY_EXTENSION[e] = kind));
add("pdf", "pdf");
add("document", "doc docx odt pages rtf");
add("spreadsheet", "xls xlsx ods numbers csv tsv");
add("presentation", "ppt pptx odp key");
add("image", "jpg jpeg png heic heif gif webp svg bmp tif tiff");
add("video", "mp4 mov mkv avi webm m4v");
add("audio", "mp3 m4a wav aac flac ogg opus");
add("archive", "zip rar 7z tar gz tgz bz2 xz");
add("code", "js ts tsx jsx py java c h cpp rs go json xml html css yaml yml toml sql sh");
add("text", "txt md log");
add("calendar", "ics");
add("contact", "vcf");
add("signed", "p7m p7s asc gpg pgp sig");
add("executable", "exe msi dmg pkg app bat cmd com scr ps1 command apk jar");

export function extensionOf(filename: string): string {
  const dot = filename.lastIndexOf(".");
  return dot > 0 ? filename.slice(dot + 1).toLowerCase() : "";
}

export function kindOf(filename: string, mime = ""): AttachmentKind {
  const byExt = BY_EXTENSION[extensionOf(filename)];
  // Executables always win: a misleading MIME type must not hide them.
  if (byExt === "executable") return byExt;
  if (mime === "application/pdf") return "pdf";
  if (mime.startsWith("image/")) return "image";
  if (mime.startsWith("video/")) return "video";
  if (mime.startsWith("audio/")) return "audio";
  if (mime === "text/calendar") return "calendar";
  return byExt ?? "other";
}

/** Solid color of the kind (icon); `tint` is the soft tile background. */
export function kindColors(kind: AttachmentKind): { solid: string; tint: string } {
  const info = KIND_INFO[kind];
  if (info.hue === null) {
    return {
      solid: "var(--primary)",
      tint: "color-mix(in oklch, var(--primary) 14%, transparent)",
    };
  }
  const c = info.chroma ?? 0.17;
  return {
    solid: `oklch(0.6 ${c} ${info.hue})`,
    tint: `oklch(0.6 ${c} ${info.hue} / 0.14)`,
  };
}

/** "Relazione_finale_v2.pdf" → "Relazione_fi…_v2.pdf": keeps the end, which holds the type. */
export function middleTruncate(name: string, max = 22): string {
  if (name.length <= max) return name;
  const tail = Math.min(8, Math.floor(max / 2));
  return `${name.slice(0, max - tail - 1)}…${name.slice(-tail)}`;
}

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  const digits = value < 10 ? 1 : 0;
  return `${value.toLocaleString("it-IT", { maximumFractionDigits: digits })} ${units[unit]}`;
}
