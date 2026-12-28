/**
 * Shows a sanitized message body in an isolated iframe (docs/SECURITY.md §4):
 * - `srcdoc` + `sandbox="allow-same-origin allow-popups"`: no scripts, forms or navigation run
 *   inside; the parent can still measure the height;
 * - a second, stricter CSP inside the document: images only from data: and the app's own
 *   protocols (the backend fetches remote images, when the user allows them);
 * - links open in the system browser, never in the WebView. They ask for a new window, which
 *   `src-tauri/src/navigation.rs` turns into the browser or a new message.
 *
 * WebKit (macOS) runs no event listener inside a frame without scripts, not even ours: the
 * clicks and keys of a message never reach the app. So the keyboard goes back to the app right
 * after a click on the message; the selected text stays, and is copied from here.
 */
import { useEffect, useMemo, useRef, useState } from "react";

import { composeMailto } from "@/features/compose/store";
import type { Oklch } from "@/lib/oklch";
import { isPhone } from "@/lib/platform";
import { useSettings } from "@/lib/settings";
import { openExternal } from "@/lib/tauri";
import { useEffectiveTheme } from "@/lib/theme";
import { cn } from "@/lib/utils";

import { cleanLink } from "./clean-link";
import { darken, parseRgb } from "./dark-mail";
import { LinkMenu, type HeldLink } from "./link-menu";
import { linkTitle } from "./link-title";
import type { MessageBody } from "./types";

const FRAME_CSP = [
  "default-src 'none'",
  "img-src data: flymail-img: flymail-cid: http://flymail-img.localhost http://flymail-cid.localhost",
  "style-src 'unsafe-inline'",
  "font-src data:",
].join("; ");

type Theme = { text: string; link: string; muted: string; paper: string; dark: boolean };

function documentFor(body: MessageBody, theme: Theme): string {
  // The same scheme as the page: with another one the frame would not be transparent.
  const base = body.plain
    ? `html{color-scheme:${theme.dark ? "dark" : "light"}}body{color:${theme.text};background:transparent;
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
body{overflow-wrap:anywhere;padding:${body.plain ? "0" : isPhone ? "10px" : "16px"}}
img{max-width:100%;height:auto}
img[data-flymail-blocked]{outline:1px dashed rgba(127,127,127,.35);min-width:12px;min-height:12px}
table{max-width:100%}
pre{white-space:pre-wrap}
.flymail-plain{white-space:normal}
</style></head><body>${body.html}</body></html>`;
}

/** Any CSS color as the browser paints it. */
function painted(color: string): Oklch | null {
  const canvas = document.createElement("canvas").getContext("2d");
  if (!canvas) return null;
  canvas.fillStyle = color;
  canvas.fillRect(0, 0, 1, 1);
  const [r, g, b] = canvas.getImageData(0, 0, 1, 1).data;
  return parseRgb(`rgb(${r}, ${g}, ${b})`)?.color ?? null;
}

/** Many messages are drawn for a page 600 px wide: a phone shows them smaller, whole. */
function fit(doc: Document) {
  const { style } = doc.body;
  if (style.zoom) return;
  const [wide, room] = [doc.documentElement.scrollWidth, doc.documentElement.clientWidth];
  // Smaller than this nobody could read: the rest is reached by scrolling.
  if (room > 0 && wide > room + 4) style.zoom = String(Math.max(0.55, room / wide));
}

function openLink(href: string) {
  if (/^https?:\/\//i.test(href)) openExternal(href);
  else if (/^mailto:/i.test(href)) void composeMailto(href);
}

/** The colors found by the last message: the next one shows its text a frame earlier. */
let lastTheme: Theme | null = null;

export function MessageFrame({
  body,
  title,
  original = false,
}: {
  body: MessageBody;
  title: string;
  /** With its own colors, also in the dark theme. */
  original?: boolean;
}) {
  const dark = useEffectiveTheme() === "dark";
  const { cleanLinks } = useSettings().privacy;
  const adapt = dark && !original && !body.plain;
  const host = useRef<HTMLDivElement>(null);
  const frame = useRef<HTMLIFrameElement>(null);
  const probe = useRef<HTMLDivElement>(null);
  const [height, setHeight] = useState(80);
  const [held, setHeld] = useState<HeldLink | null>(null);
  const [theme, setTheme] = useState(() => (lastTheme?.dark === dark ? lastTheme : null));

  // Colors of the app's theme, resolved (the iframe does not see our CSS variables).
  useEffect(() => {
    const el = probe.current;
    if (!el) return;
    const color = (cls: string) => {
      const span = el.querySelector<HTMLElement>(cls);
      return span ? getComputedStyle(span).color : "inherit";
    };
    // After the theme of the page has changed.
    const id = requestAnimationFrame(() => {
      lastTheme = {
        text: color(".t-text"),
        link: color(".t-link"),
        muted: color(".t-muted"),
        paper: color(".t-paper"),
        dark,
      };
      setTheme(lastTheme);
    });
    return () => cancelAnimationFrame(id);
  }, [dark]);

  const srcDoc = useMemo(() => (theme ? documentFor(body, theme) : ""), [body, theme]);
  // Another document for each way of showing it: the colors of the first are gone.
  const version = `${adapt}:${theme?.dark}`;
  const paper = theme?.paper;
  /** The document whose colors are right: until then it would flash white. */
  const [shown, setShown] = useState<string | null>(null);
  const ready = !adapt || shown === `${version}:${srcDoc}`;

  // As soon as the text is there, without waiting for the images.
  useEffect(() => {
    if (!adapt || !paper || !srcDoc) return;
    let id = 0;
    const look = () => {
      const doc = frame.current?.contentDocument;
      if (!doc || doc.URL !== "about:srcdoc" || doc.readyState === "loading") {
        id = requestAnimationFrame(look);
        return;
      }
      const color = painted(paper);
      if (color) darken(doc, color);
      setShown(`${version}:${srcDoc}`);
    };
    look();
    return () => cancelAnimationFrame(id);
  }, [adapt, paper, srcDoc, version]);

  useEffect(() => {
    const iframe = frame.current;
    if (!iframe || !srcDoc) return;
    let observer: ResizeObserver | null = null;
    const onLoad = () => {
      const doc = iframe.contentDocument;
      if (!doc) return;
      const measure = () => {
        if (isPhone) fit(doc);
        setHeight(Math.ceil(doc.documentElement.scrollHeight));
      };
      measure();
      observer = new ResizeObserver(measure);
      observer.observe(doc.documentElement);
      for (const a of doc.querySelectorAll<HTMLAnchorElement>("a[href]")) {
        if (cleanLinks) a.setAttribute("href", cleanLink(a.getAttribute("href") ?? ""));
        a.target = "_blank";
        a.rel = "noopener noreferrer";
        a.title = linkTitle(a.textContent ?? "", a.href);
      }
      // Where listeners do run (Chromium) the link is opened from here.
      const follow = (e: Event) => {
        const a = (e.target as Element | null)?.closest?.("a[href]");
        if (!a) return;
        e.preventDefault();
        openLink(a.getAttribute("href") ?? "");
      };
      doc.addEventListener("click", follow);
      doc.addEventListener("auxclick", follow);
      if (isPhone)
        doc.addEventListener("contextmenu", (e) => {
          const a = (e.target as Element | null)?.closest?.("a[href]");
          const href = a?.getAttribute("href") ?? "";
          // The rest of the text is selected as Android does.
          if (!/^(https?:\/\/|mailto:)/i.test(href)) return;
          e.preventDefault();
          setHeld({ text: a?.textContent ?? "", href });
        });
    };
    iframe.addEventListener("load", onLoad);
    return () => {
      iframe.removeEventListener("load", onLoad);
      observer?.disconnect();
    };
  }, [srcDoc, version, cleanLinks]);

  useEffect(() => {
    const iframe = frame.current;
    const home = host.current;
    // On a phone there is no keyboard to give back, and moving the focus would close the menu
    // of Android with "Copia".
    if (isPhone || !iframe || !home) return;
    let tabbedAt = -Infinity;
    let timer: number | undefined;
    const selection = () => iframe.contentDocument?.getSelection() ?? null;

    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Tab") tabbedAt = performance.now();
    };
    const onBlur = () => {
      // With Tab the user is going through the links of the message: leave them there.
      if (document.activeElement !== iframe || performance.now() - tabbedAt < 100) return;
      let last: string | null = null;
      window.clearInterval(timer);
      timer = window.setInterval(() => {
        if (document.activeElement !== iframe) {
          window.clearInterval(timer);
          return;
        }
        // Not while the selection is still growing.
        const now = selection()?.toString() ?? "";
        if (now === last) {
          window.clearInterval(timer);
          home.focus({ preventScroll: true });
          window.focus();
        }
        last = now;
      }, 200);
    };
    const onCopy = (e: ClipboardEvent) => {
      const chosen = selection();
      if (document.activeElement !== home || !chosen || chosen.isCollapsed) return;
      if (e.type === "copy") {
        const holder = document.implementation.createHTMLDocument("").createElement("div");
        holder.append(chosen.getRangeAt(0).cloneContents());
        e.clipboardData?.setData("text/plain", chosen.toString());
        e.clipboardData?.setData("text/html", holder.innerHTML);
      }
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("blur", onBlur);
    document.addEventListener("copy", onCopy);
    // WebKit enables Copy only when this one is taken too.
    document.addEventListener("beforecopy", onCopy as EventListener);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("blur", onBlur);
      document.removeEventListener("copy", onCopy);
      document.removeEventListener("beforecopy", onCopy as EventListener);
    };
  }, [srcDoc]);

  /** After a click on the message, ⌘A selects its text and not the conversations. */
  const selectAll = (e: React.KeyboardEvent) => {
    const doc = frame.current?.contentDocument;
    if (!doc || e.key.toLowerCase() !== "a" || !(e.metaKey || e.ctrlKey)) return;
    e.preventDefault();
    doc.getSelection()?.selectAllChildren(doc.body);
  };

  return (
    <div ref={host} tabIndex={-1} className="outline-none" onKeyDown={selectAll}>
      {isPhone && <LinkMenu link={held} onOpen={openLink} onClose={() => setHeld(null)} />}
      <div ref={probe} aria-hidden className="hidden">
        <span className="t-text text-foreground/90" />
        <span className="t-link text-primary" />
        <span className="t-muted text-muted-foreground" />
        <span className="t-paper text-island" />
      </div>
      {srcDoc && (
        <iframe
          key={version}
          ref={frame}
          title={title}
          sandbox="allow-same-origin allow-popups"
          srcDoc={srcDoc}
          referrerPolicy="no-referrer"
          style={{ height }}
          className={cn(
            "block w-full border-0",
            !body.plain && "overflow-hidden rounded-[10px] border",
            !body.plain && (adapt ? "bg-island" : "bg-white"),
            !ready && "invisible",
          )}
        />
      )}
    </div>
  );
}
