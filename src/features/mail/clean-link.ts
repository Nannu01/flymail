/** Parameters that only tell who clicked, not what to open. */
const TRACKING =
  /^(utm_\w+|mc_(cid|eid)|fbclid|gclid|gclsrc|dclid|gbraid|wbraid|msclkid|yclid|twclid|ttclid|igshid|_hs(enc|mi)|__hs\w+|hsctatracking|mkt_tok|vero_(id|conv)|oly_(anon|enc)_id|wickedid|rb_clickid|s_cid|ml_subscriber(_hash)?|_kx|_ke|_openstat|cmpid|trk_\w+|sc_(campaign|channel|content|medium|outcome|geo|country))$/i;

/** The same link without the parameters that follow the reader (Settings → Privacy). */
export function cleanLink(href: string): string {
  if (!/^https?:/i.test(href) || !href.includes("?")) return href;
  const [rest, ...hash] = href.split("#");
  const at = rest!.indexOf("?");
  const query = rest!.slice(at + 1).split("&");
  // Piece by piece: writing the others again could break signed links.
  const kept = query.filter((p) => {
    const name = p.split("=")[0]!;
    try {
      return !TRACKING.test(decodeURIComponent(name));
    } catch {
      return true;
    }
  });
  if (kept.length === query.length) return href;
  const base = rest!.slice(0, at) + (kept.length > 0 ? `?${kept.join("&")}` : "");
  return hash.length > 0 ? `${base}#${hash.join("#")}` : base;
}
