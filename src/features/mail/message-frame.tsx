/**
 * Shows a sanitized message body in an isolated iframe (docs/SECURITY.md §4):
 * - `srcdoc` + `sandbox="allow-same-origin"`: no scripts, forms, popups or navigation run
 *   inside; the parent can still measure the height and catch link clicks;
 * - a second, stricter CSP inside the document: images only from data: and the app's own
 *   protocols (the backend fetches remote images, when the user allows them);
 * - links open in the system browser, never in the WebView.
 */
import { useEffect, useMemo, useRef, useState } from "react";
import { toast } from "sonner";

import { openExternal } from "@/lib/tauri";
import { cn } from "@/lib/utils";

import type { MessageBody } from "./types";

const FRAME_CSP = [
  "default-src 'none'",
  "img-src data: flymail-img: flymail-cid: http://flymail-img.localhost http://flymail-cid.localhost",
  "style-src 'unsafe-inline'",
  "font-src data:",
].join("; ");

type Theme = { text: string; link: string; muted: string; plainBg: string };

function documentFor(body: MessageBody, theme: Theme): string {
  const base = body.plain
    ? `html{color-scheme:light dark}body{color:${theme.text};background:transparent;
       font:15px/1.65 system-ui,-apple-system,"Segoe UI",sans-serif}
       a{color:${theme.link}}blockquote{color:${theme.muted}}`
    : `html{color-scheme:light}body{color:#1f2328;background:#fff;
       font:14px/1.5 system-ui,-apple-system,"Segoe UI",Helvetica,Arial,sans-serif}`;
  return `<!doctype html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${FRAME_CSP}">
<meta name="referrer" content="no-referrer">
<style>
html,body{margin:0;padding:0}
${base}
body{overflow-wrap:anywhere;padding:${body.plain ? "0" : "16px"}}
img{max-width:100%;height:auto}
img[data-flymail-blocked]{outline:1px dashed rgba(127,127,127,.35);min-width:12px;min-height:12px}
table{max-width:100%}
pre{white-space:pre-wrap}
.flymail-plain{white-space:normal}
</style></head><body>${body.html}</body></html>`;
}

export function MessageFrame({ body, title }: { body: MessageBody; title: string }) {
  const frame = useRef<HTMLIFrameElement>(null);
  const probe = useRef<HTMLDivElement>(null);
  const [height, setHeight] = useState(80);
  const [theme, setTheme] = useState<Theme | null>(null);

  // Colors of the app's theme, resolved (the iframe does not see our CSS variables).
  useEffect(() => {
    const el = probe.current;
    if (!el) return;
    const color = (cls: string) => {
      const span = el.querySelector<HTMLElement>(cls);
      return span ? getComputedStyle(span).color : "inherit";
    };
    setTheme({
      text: color(".t-text"),
      link: color(".t-link"),
      muted: color(".t-muted"),
      plainBg: "transparent",
    });
  }, []);

  const srcDoc = useMemo(() => (theme ? documentFor(body, theme) : ""), [body, theme]);

  useEffect(() => {
    const iframe = frame.current;
    if (!iframe || !srcDoc) return;
    let observer: ResizeObserver | null = null;
    const onLoad = () => {
      const doc = iframe.contentDocument;
      if (!doc) return;
      const measure = () => setHeight(Math.ceil(doc.documentElement.scrollHeight));
      measure();
      observer = new ResizeObserver(measure);
      observer.observe(doc.documentElement);
      doc.addEventListener("click", (e) => {
        const a = (e.target as Element | null)?.closest?.("a[href]");
        if (!a) return;
        e.preventDefault();
        const href = a.getAttribute("href") ?? "";
        if (/^https?:\/\//i.test(href)) openExternal(href);
        else if (/^mailto:/i.test(href)) toast("La composizione arriva nella fase 3");
      });
    };
    iframe.addEventListener("load", onLoad);
    return () => {
      iframe.removeEventListener("load", onLoad);
      observer?.disconnect();
    };
  }, [srcDoc]);

  return (
    <>
      <div ref={probe} aria-hidden className="hidden">
        <span className="t-text text-foreground/90" />
        <span className="t-link text-primary" />
        <span className="t-muted text-muted-foreground" />
      </div>
      {srcDoc && (
        <iframe
          ref={frame}
          title={title}
          sandbox="allow-same-origin"
          srcDoc={srcDoc}
          referrerPolicy="no-referrer"
          style={{ height }}
          className={cn(
            "block w-full border-0",
            !body.plain && "overflow-hidden rounded-[10px] border bg-white",
          )}
        />
      )}
    </>
  );
}
