/**
 * PDF pages drawn on canvases by pdf.js. Scripts and forms inside the PDF never run: only
 * the page pictures are rendered, with no links and no network (all data files are bundled).
 */
import { Loader2, Minus, Plus } from "lucide-react";
import {
  getDocument,
  GlobalWorkerOptions,
  type PDFDocumentProxy,
} from "pdfjs-dist/legacy/build/pdf.mjs";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import { useEffect, useRef, useState } from "react";

import { Button } from "@/components/ui/button";

GlobalWorkerOptions.workerSrc = workerUrl;

const ZOOMS = [0.5, 0.75, 1, 1.25, 1.5, 2, 3];

export default function PdfViewer({ base64 }: { base64: string }) {
  const [doc, setDoc] = useState<PDFDocumentProxy | null>(null);
  const [failed, setFailed] = useState<"password" | "broken" | null>(null);
  const [zoom, setZoom] = useState(1);

  useEffect(() => {
    const data = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
    const task = getDocument({
      data,
      cMapUrl: "/pdfjs/cmaps/",
      standardFontDataUrl: "/pdfjs/standard_fonts/",
      wasmUrl: "/pdfjs/wasm/",
      useWasm: false,
      enableXfa: false,
    });
    let disposed = false;
    task.promise.then(
      (d) => !disposed && setDoc(d),
      (e: unknown) => {
        if (!disposed) setFailed((e as Error).name === "PasswordException" ? "password" : "broken");
      },
    );
    return () => {
      disposed = true;
      void task.destroy();
    };
  }, [base64]);

  if (failed)
    return (
      <p className="flex h-full items-center justify-center px-8 text-center text-sm text-muted-foreground">
        {failed === "password"
          ? "Questo PDF è protetto da password: salvalo e aprilo con un'altra app."
          : "Questo PDF è danneggiato e non si può mostrare."}
      </p>
    );
  if (!doc)
    return (
      <div className="flex h-full items-center justify-center text-muted-foreground">
        <Loader2 className="size-5 animate-spin" />
      </div>
    );
  const step = (d: number) =>
    setZoom((z) => ZOOMS[Math.max(0, Math.min(ZOOMS.length - 1, ZOOMS.indexOf(z) + d))]!);
  return (
    <div className="flex h-full flex-col">
      <div className="flex shrink-0 items-center justify-center gap-1 border-b py-1 text-xs text-muted-foreground tabular">
        <span className="mr-3">{doc.numPages === 1 ? "1 pagina" : `${doc.numPages} pagine`}</span>
        <Button variant="ghost" size="icon-xs" aria-label="Riduci" onClick={() => step(-1)}>
          <Minus />
        </Button>
        <span className="w-10 text-center">{Math.round(zoom * 100)}%</span>
        <Button variant="ghost" size="icon-xs" aria-label="Ingrandisci" onClick={() => step(1)}>
          <Plus />
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto p-4">
        <div className="mx-auto flex w-fit flex-col gap-4">
          {Array.from({ length: doc.numPages }, (_, i) => (
            <Page key={i} doc={doc} number={i + 1} zoom={zoom} />
          ))}
        </div>
      </div>
    </div>
  );
}

/** Drawn when it comes near the visible area; until then an A4 placeholder keeps its place. */
function Page({ doc, number, zoom }: { doc: PDFDocumentProxy; number: number; zoom: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [near, setNear] = useState(false);
  const [size, setSize] = useState({ width: 595, height: 842 });

  useEffect(() => {
    const observer = new IntersectionObserver(
      (entries) => setNear(entries.some((e) => e.isIntersecting)),
      { rootMargin: "800px" },
    );
    observer.observe(canvas.current!);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    if (!near) return;
    let disposed = false;
    let cancel = () => {};
    void (async () => {
      try {
        const page = await doc.getPage(number);
        const el = canvas.current;
        if (disposed || !el) return;
        const base = page.getViewport({ scale: 1 });
        setSize({ width: base.width, height: base.height });
        // Large zooms on dense screens would need huge bitmaps: cap them.
        const wanted = zoom * 1.25 * window.devicePixelRatio;
        const scale = Math.min(wanted, 5000 / Math.max(base.width, base.height));
        const viewport = page.getViewport({ scale });
        el.width = Math.floor(viewport.width);
        el.height = Math.floor(viewport.height);
        const task = page.render({ canvas: el, viewport });
        cancel = () => task.cancel();
        await task.promise;
      } catch {
        // Cancelled by a scroll or a zoom, or a broken page: the page stays blank.
      }
    })();
    return () => {
      disposed = true;
      cancel();
    };
  }, [doc, number, zoom, near]);

  return (
    <canvas
      ref={canvas}
      role="img"
      aria-label={`Pagina ${number}`}
      className="rounded-sm bg-white shadow-md"
      style={{ width: size.width * zoom * 1.25, height: size.height * zoom * 1.25 }}
    />
  );
}
