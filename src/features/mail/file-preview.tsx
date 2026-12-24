/**
 * Preview of attachments that are not images (docs/UI_SPEC.md §6): PDF, text and code. The
 * backend looks at the content first: a program named `.pdf` never gets here.
 */
import { useQuery } from "@tanstack/react-query";
import { Download, Loader2 } from "lucide-react";
import { lazy, Suspense, useEffect } from "react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { api } from "@/lib/tauri";

import type { Attachment } from "./types";

// pdf.js is large: loaded with the first PDF.
const PdfViewer = lazy(() => import("./pdf-viewer"));

// eslint-disable-next-line react-refresh/only-export-components -- belongs with the dialog
export function canPreview(a: Attachment): boolean {
  return ["pdf", "text", "code", "calendar"].includes(a.kind);
}

export function FilePreviewDialog({
  file,
  onClose,
  onSave,
  onSuspicious,
  errorText,
}: {
  file: Attachment | null;
  onClose: () => void;
  onSave: (id: number) => void;
  onSuspicious: (id: number, reason: string) => void;
  errorText: (e: unknown) => string;
}) {
  const q = useQuery({
    queryKey: ["attachment-preview", file?.id],
    queryFn: () => api.mail.previewAttachment(file!.id),
    enabled: file !== null,
    // Whole files: do not keep them once the preview is closed.
    gcTime: 0,
    staleTime: Infinity,
    retry: false,
  });
  const data = file ? q.data : undefined;

  useEffect(() => {
    if (file && data?.kind === "suspicious") onSuspicious(file.id, data.reason);
  }, [file, data, onSuspicious]);

  return (
    <Dialog
      open={file !== null && data?.kind !== "suspicious"}
      onOpenChange={(open) => !open && onClose()}
    >
      <DialogContent className="flex h-[88vh] max-w-[min(92vw,1000px)] flex-col gap-3 sm:max-w-[min(92vw,1000px)]">
        <div className="flex items-center gap-3 pr-8">
          <DialogTitle className="min-w-0 flex-1 truncate text-sm">{file?.filename}</DialogTitle>
          <Button size="sm" variant="outline" onClick={() => file && onSave(file.id)}>
            <Download /> Salva
          </Button>
        </div>
        <DialogDescription className="sr-only">Anteprima dell'allegato</DialogDescription>
        <div className="min-h-0 flex-1 overflow-hidden rounded-lg border bg-canvas">
          {q.isError ? (
            <Note>{errorText(q.error)}</Note>
          ) : data?.kind === "pdf" ? (
            <Suspense fallback={<Spinner />}>
              <PdfViewer base64={data.base64} />
            </Suspense>
          ) : data?.kind === "text" ? (
            <pre className="h-full overflow-auto p-4 font-mono text-xs whitespace-pre-wrap select-text">
              {data.text}
              {data.truncated && "\n\n… (il file continua: salvalo per leggerlo tutto)"}
            </pre>
          ) : data?.kind === "unsupported" ? (
            <Note>Non riesco a mostrare questo file. Salvalo per aprirlo con un'altra app.</Note>
          ) : (
            <Spinner />
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}

function Spinner() {
  return (
    <div className="flex h-full items-center justify-center text-muted-foreground">
      <Loader2 className="size-5 animate-spin" />
    </div>
  );
}

function Note({ children }: { children: React.ReactNode }) {
  return (
    <p className="flex h-full items-center justify-center px-8 text-center text-sm text-muted-foreground">
      {children}
    </p>
  );
}
