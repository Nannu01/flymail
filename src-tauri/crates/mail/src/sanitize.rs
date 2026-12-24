//! Safe rendering of email HTML (`docs/SECURITY.md` §4).
//!
//! 1. `ammonia` keeps an allowlist of tags, attributes and URL schemes.
//! 2. `lol_html` rewrites the clean HTML: remote images become placeholders
//!    (`flymail-img:<message>/<n>`, loaded only through the backend proxy when the user allows
//!    it), `cid:` images point to the internal `flymail-cid:` protocol, tracking pixels are
//!    removed, tracking parameters are stripped from links, `style` attributes keep only an
//!    allowlist of CSS properties (ammonia cannot filter them while keeping `<style>` blocks).
//!
//! The result is shown in an iframe without `allow-scripts` and with its own CSP, so even a
//! sanitizer bug could not run code or load anything remote.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::rc::Rc;

use lol_html::html_content::{ContentType, Element};
use lol_html::{RewriteStrSettings, element, rewrite_str, text};

/// Bump when the policy changes: stored bodies with an older version are sanitized again.
pub const SANITIZER_VERSION: i64 = 1;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Clean {
    pub html: String,
    /// Remote image URLs, indexed by the `<n>` of their placeholder.
    pub remote_images: Vec<String>,
    pub trackers_blocked: i64,
}

const TAGS: &[&str] = &[
    "a",
    "abbr",
    "address",
    "b",
    "bdi",
    "bdo",
    "big",
    "blockquote",
    "br",
    "caption",
    "center",
    "cite",
    "code",
    "col",
    "colgroup",
    "dd",
    "del",
    "details",
    "dfn",
    "div",
    "dl",
    "dt",
    "em",
    "font",
    "figcaption",
    "figure",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "i",
    "img",
    "ins",
    "kbd",
    "li",
    "mark",
    "ol",
    "p",
    "pre",
    "q",
    "s",
    "samp",
    "small",
    "span",
    "strike",
    "strong",
    "style",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "time",
    "tr",
    "tt",
    "u",
    "ul",
    "var",
    "wbr",
];

const ATTRIBUTES: &[&str] = &[
    "align",
    "bgcolor",
    "border",
    "cellpadding",
    "cellspacing",
    "class",
    "color",
    "colspan",
    "dir",
    "face",
    "height",
    "lang",
    "rowspan",
    "size",
    "style",
    "title",
    "valign",
    "width",
];

/// CSS properties kept in `style` attributes. No `position`, no `background` shorthand or
/// `background-image` (they carry `url()`), no `content`, `behavior` or bindings.
const CSS_PROPERTIES: &[&str] = &[
    "background-color",
    "border",
    "border-bottom",
    "border-bottom-color",
    "border-bottom-style",
    "border-bottom-width",
    "border-collapse",
    "border-color",
    "border-left",
    "border-left-color",
    "border-left-style",
    "border-left-width",
    "border-radius",
    "border-right",
    "border-right-color",
    "border-right-style",
    "border-right-width",
    "border-spacing",
    "border-style",
    "border-top",
    "border-top-color",
    "border-top-style",
    "border-top-width",
    "border-width",
    "box-sizing",
    "clear",
    "color",
    "direction",
    "display",
    "float",
    "font",
    "font-family",
    "font-size",
    "font-style",
    "font-variant",
    "font-weight",
    "height",
    "letter-spacing",
    "line-height",
    "list-style",
    "list-style-position",
    "list-style-type",
    "margin",
    "margin-bottom",
    "margin-left",
    "margin-right",
    "margin-top",
    "max-height",
    "max-width",
    "min-height",
    "min-width",
    "opacity",
    "overflow",
    "padding",
    "padding-bottom",
    "padding-left",
    "padding-right",
    "padding-top",
    "table-layout",
    "text-align",
    "text-decoration",
    "text-indent",
    "text-transform",
    "vertical-align",
    "white-space",
    "width",
    "word-break",
    "word-spacing",
    "word-wrap",
    "overflow-wrap",
];

/// Hosts (or host suffixes) that only serve open-tracking pixels and click redirects.
const TRACKER_HOSTS: &[&str] = &[
    "list-manage.com",
    "mailchimp.com",
    "mandrillapp.com",
    "sendgrid.net",
    "hubspotemail.net",
    "hubspotlinks.com",
    "mailgun.org",
    "mailjet.com",
    "sparkpostmail.com",
    "pstmrk.it",
    "mlsend.com",
    "convertkit-mail.com",
    "createsend1.com",
    "exacttarget.com",
    "rs6.net",
    "mixmax.com",
    "mailtrack.io",
    "getnotify.com",
    "bananatag.com",
    "yesware.com",
    "streak.com",
    "superhuman.com",
];

const TRACKING_PARAMS: &[&str] = &[
    "fbclid",
    "gclid",
    "dclid",
    "mc_eid",
    "mc_cid",
    "_hsenc",
    "_hsmi",
    "mkt_tok",
    "yclid",
    "igshid",
    "oly_enc_id",
    "oly_anon_id",
    "vero_id",
    "trk",
    "trkcampaign",
];

fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_lowercase))
}

fn is_tracker_host(host: &str) -> bool {
    TRACKER_HOSTS
        .iter()
        .any(|t| host == *t || host.ends_with(&format!(".{t}")))
}

fn tiny(value: Option<String>) -> bool {
    value
        .and_then(|v| v.trim().trim_end_matches("px").parse::<f32>().ok())
        .is_some_and(|n| n <= 2.0)
}

fn looks_like_pixel(el: &Element<'_, '_>, src: &str) -> bool {
    let style = el
        .get_attribute("style")
        .unwrap_or_default()
        .replace(' ', "")
        .to_lowercase();
    let hidden = style.contains("display:none")
        || style.contains("visibility:hidden")
        || style.contains("opacity:0;")
        || style.ends_with("opacity:0");
    let small = tiny(el.get_attribute("width")) && tiny(el.get_attribute("height"));
    let path = src.to_lowercase();
    let pixel_path = [
        "/open", "/track", "pixel", "beacon", "/wf/open", "/o.gif", "/e.gif",
    ]
    .iter()
    .any(|p| path.contains(p));
    hidden
        || small
        || (pixel_path && host_of(src).is_some_and(|h| is_tracker_host(&h)))
        || host_of(src).is_some_and(|h| is_tracker_host(&h) && pixel_path)
}

/// Removes tracking parameters from a link (`utm_*`, `fbclid`, …).
#[must_use]
pub fn strip_tracking_params(href: &str) -> String {
    let Ok(mut url) = url::Url::parse(href) else {
        return href.to_owned();
    };
    if url.query().is_none() {
        return href.to_owned();
    }
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| {
            let k = k.to_lowercase();
            !k.starts_with("utm_") && !TRACKING_PARAMS.contains(&k.as_str())
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.is_empty() {
        url.set_query(None);
    } else {
        url.query_pairs_mut().clear().extend_pairs(kept);
    }
    url.to_string()
}

/// `<style>` blocks are kept for layout (the iframe CSP stops any remote load anyway), but
/// `@import`, `expression()`, bindings and remote `url()` are removed.
fn clean_css(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    for line in css.split_inclusive(['\n', ';', '}']) {
        let lower = line.to_lowercase();
        if lower.contains("@import")
            || lower.contains("expression(")
            || lower.contains("behavior:")
            || lower.contains("-moz-binding")
            || lower.contains("javascript:")
        {
            continue;
        }
        if lower.contains("url(") {
            let mut rest = line;
            let mut keep = String::new();
            while let Some(i) = rest.to_lowercase().find("url(") {
                keep.push_str(&rest[..i]);
                let after = &rest[i + 4..];
                let end = after.find(')').map_or(after.len(), |e| e + 1);
                let inner = after.trim_start_matches(['"', '\'', ' ']).to_lowercase();
                if inner.starts_with("data:image/") || inner.starts_with("cid:") {
                    keep.push_str("url(");
                    keep.push_str(&after[..end]);
                } else {
                    keep.push_str("none");
                }
                rest = &after[end..];
            }
            keep.push_str(rest);
            out.push_str(&keep);
        } else {
            out.push_str(line);
        }
    }
    out
}

/// Keeps the allowed declarations of a `style` attribute, without `url()`, `expression()` or
/// `!important` tricks that would escape the filter.
fn clean_style_attr(style: &str) -> String {
    style
        .split(';')
        .filter_map(|decl| {
            let (prop, value) = decl.split_once(':')?;
            let prop = prop.trim().to_lowercase();
            let value = value.trim();
            let lower = value.to_lowercase();
            let unsafe_value = [
                "url(",
                "expression(",
                "javascript:",
                "\\",
                "@import",
                "behavior",
            ]
            .iter()
            .any(|bad| lower.contains(bad));
            (CSS_PROPERTIES.contains(&prop.as_str()) && !unsafe_value && !value.is_empty())
                .then(|| format!("{prop}:{value}"))
        })
        .collect::<Vec<_>>()
        .join(";")
}

fn ammonia_builder() -> ammonia::Builder<'static> {
    let mut b = ammonia::Builder::empty();
    b.add_tags(TAGS)
        .add_generic_attributes(ATTRIBUTES)
        .add_tag_attributes("a", ["href", "name", "target"])
        .add_tag_attributes(
            "img",
            ["src", "alt", "width", "height", "border", "align", "style"],
        )
        .add_tag_attributes("td", ["background"])
        .add_tag_attributes("table", ["background"])
        .add_tag_attributes("ol", ["start", "type"])
        .add_tag_attributes("time", ["datetime"])
        .url_schemes(
            ["http", "https", "mailto", "tel", "cid", "data"]
                .into_iter()
                .collect(),
        )
        .link_rel(Some("noopener noreferrer"))
        .strip_comments(true)
        .clean_content_tags(
            ["script", "noscript", "title", "head", "template"]
                .into_iter()
                .collect(),
        )
        .attribute_filter(|element, attribute, value| {
            match (element, attribute) {
                // `background=` on tables is a remote image in disguise.
                (_, "background") => None,
                // Only image data URIs, never `data:text/html`.
                (_, "src" | "href") if value.trim_start().to_lowercase().starts_with("data:") => {
                    let v = value.trim_start().to_lowercase();
                    (attribute == "src"
                        && [
                            "data:image/png",
                            "data:image/jpeg",
                            "data:image/gif",
                            "data:image/webp",
                        ]
                        .iter()
                        .any(|p| v.starts_with(p)))
                    .then(|| value.into())
                }
                ("a", "href") if value.trim_start().to_lowercase().starts_with("cid:") => None,
                _ => Some(value.into()),
            }
        });
    b
}

/// Sanitizes the HTML body of message `message_id`.
#[must_use]
pub fn clean_html(html: &str, message_id: i64) -> Clean {
    let safe = ammonia_builder().clean(html).to_string();
    let remote: Rc<RefCell<Vec<String>>> = Rc::default();
    let trackers = Rc::new(RefCell::new(0i64));
    let seen: Rc<RefCell<HashSet<String>>> = Rc::default();
    let rewritten = rewrite_str(
        &safe,
        RewriteStrSettings {
            element_content_handlers: vec![
                element!("img[src]", {
                    let remote = remote.clone();
                    let trackers = trackers.clone();
                    let seen = seen.clone();
                    move |el| {
                        let src = html_unescape(&el.get_attribute("src").unwrap_or_default());
                        let lower = src.trim().to_lowercase();
                        if lower.starts_with("cid:") {
                            let cid = src.trim()[4..].trim_matches(['<', '>']);
                            let encoded = url::form_urlencoded::byte_serialize(cid.as_bytes())
                                .collect::<String>();
                            el.set_attribute(
                                "src",
                                &format!("flymail-cid:{message_id}/{encoded}"),
                            )?;
                        } else if lower.starts_with("http://") || lower.starts_with("https://") {
                            if looks_like_pixel(el, &src) {
                                *trackers.borrow_mut() += 1;
                                el.remove();
                                return Ok(());
                            }
                            let mut list = remote.borrow_mut();
                            let index = list.iter().position(|u| *u == src).unwrap_or_else(|| {
                                list.push(src.clone());
                                list.len() - 1
                            });
                            seen.borrow_mut().insert(src.clone());
                            el.set_attribute("src", &format!("flymail-img:{message_id}/{index}"))?;
                            el.set_attribute("data-flymail-remote", "")?;
                        }
                        Ok(())
                    }
                }),
                element!("a[href]", |el| {
                    let href = html_unescape(&el.get_attribute("href").unwrap_or_default());
                    if href.starts_with("http://") || href.starts_with("https://") {
                        el.set_attribute("href", &attr_escape(&strip_tracking_params(&href)))?;
                    }
                    el.set_attribute("target", "_blank")?;
                    Ok(())
                }),
                element!("[style]", |el| {
                    let style = attr_escape(&clean_style_attr(&html_unescape(
                        &el.get_attribute("style").unwrap_or_default(),
                    )));
                    if style.is_empty() {
                        el.remove_attribute("style");
                    } else {
                        el.set_attribute("style", &style)?;
                    }
                    Ok(())
                }),
                text!("style", |t| {
                    let cleaned = clean_css(t.as_str());
                    t.replace(&cleaned, ContentType::Html);
                    Ok(())
                }),
            ],
            ..RewriteStrSettings::new()
        },
    )
    .unwrap_or_else(|_| {
        // Unreachable in practice (ammonia's output is well-formed); never fall back to raw
        // HTML: drop every image instead.
        ammonia::Builder::default()
            .rm_tags(["img"])
            .clean(&safe)
            .to_string()
    });
    let remote_images = remote.borrow().clone();
    let trackers_blocked = *trackers.borrow();
    Clean {
        html: rewritten,
        remote_images,
        trackers_blocked,
    }
}

/// How [`text_to_html`] output starts: the reader styles plain-text mail with the app's theme.
pub const PLAIN_MARKER: &str = "<div class=\"flymail-plain\">";

/// Plain-text body shown as HTML: escaped, links made clickable, line breaks kept.
#[must_use]
pub fn text_to_html(text: &str) -> String {
    let mut out = String::from(PLAIN_MARKER);
    for (i, line) in text.lines().enumerate() {
        if i > 0 {
            out.push_str("<br>");
        }
        let mut first = true;
        for word in line.split(' ') {
            if !first {
                out.push(' ');
            }
            first = false;
            let trimmed = word.trim_end_matches(['.', ',', ')', ';', ':', '!', '?']);
            if (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
                && url::Url::parse(trimmed).is_ok()
            {
                let tail = &word[trimmed.len()..];
                let href = strip_tracking_params(trimmed);
                let _ = write!(
                    out,
                    "<a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">{}</a>{}",
                    escape(&href),
                    escape(trimmed),
                    escape(tail)
                );
            } else {
                out.push_str(&escape(word));
            }
        }
    }
    out.push_str("</div>");
    out
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Decodes the entities of an attribute value or a Gmail snippet (`&amp;`, `&#39;`, `&#x2F;`).
#[must_use]
pub fn html_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|&e| e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            _ => entity
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        if let Some(c) = decoded {
            out.push(c);
            rest = &rest[end + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn attr_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOSTILE: &str = r#"<html><head><title>x</title><script>alert(1)</script>
<style>@import url(https://evil.com/a.css); body{background:url(https://evil.com/bg.png);color:red}</style>
</head><body onload="steal()">
<p style="position:fixed;top:0;color:blue;background-image:url(https://evil.com/x)">Ciao</p>
<img src="https://evil.com/pixel.gif" width="1" height="1">
<img src="https://cdn.shop.it/banner.jpg" alt="banner" onerror="steal()">
<img src="https://cdn.shop.it/banner.jpg">
<img src="cid:logo@x">
<img src="data:image/png;base64,iVBORw0KGgo=">
<img src="data:text/html,<script>alert(1)</script>">
<a href="javascript:alert(1)">js</a>
<a href="https://shop.it/p?id=4&utm_source=mail&fbclid=abc">link</a>
<iframe src="https://evil.com"></iframe><form action="https://evil.com"><input name=p></form>
<svg onload="alert(1)"><circle/></svg>
<svg><a><set attributeName="href" to="javascript:alert(1)"/><animate attributeName="href" values="javascript:alert(1)"/><text>x</text></a></svg>
<math><mtext><style><img src=x onerror=alert(1)></style></mtext></math>
<table background="https://evil.com/t.png"><tr><td>cella</td></tr></table>
<object data="x.swf"></object><meta http-equiv="refresh" content="0;url=https://evil.com">
<img src="https://open.convertkit-mail.com/abc/open">
</body></html>"#;

    #[test]
    fn removes_everything_that_runs_or_phones_home() {
        let clean = clean_html(HOSTILE, 42);
        let h = clean.html.to_lowercase();
        for bad in [
            "<script",
            "onload",
            "onerror",
            "javascript:",
            "<iframe",
            "<form",
            "<input",
            "<svg",
            "<set",
            "<animate",
            "<math",
            "<object",
            "<meta",
            "position",
            "background-image",
            "evil.com",
            "@import",
            "data:text/html",
            "utm_source",
            "fbclid",
        ] {
            assert!(!h.contains(bad), "{bad} survived in {}", clean.html);
        }
        assert!(h.contains("ciao"));
        assert!(h.contains("color:blue") || h.contains("color: blue"));
        assert!(h.contains("cella"));
        assert!(h.contains("https://shop.it/p?id=4"));
        assert!(clean.html.contains("src=\"flymail-cid:42/logo%40x\""));
        assert!(clean.html.contains("src=\"flymail-img:42/0\""));
        assert!(clean.html.contains("data:image/png;base64"));
        // The banner appears twice but is fetched once.
        assert_eq!(clean.remote_images, ["https://cdn.shop.it/banner.jpg"]);
        assert_eq!(clean.trackers_blocked, 2);
        assert!(h.contains("noopener noreferrer"));
    }

    #[test]
    fn plain_text_is_escaped_and_linked() {
        let html =
            text_to_html("Ciao <b>Mario</b>,\nvedi https://polito.it/x?utm_medium=a.\nA presto");
        assert!(html.contains("&lt;b&gt;Mario&lt;/b&gt;"));
        assert!(html.contains("<a href=\"https://polito.it/x\""));
        assert!(html.contains("</a>.<br>A presto"));
    }

    #[test]
    fn strips_only_tracking_params() {
        assert_eq!(
            strip_tracking_params("https://a.it/?q=1&utm_campaign=x&gclid=2"),
            "https://a.it/?q=1"
        );
        assert_eq!(
            strip_tracking_params("https://a.it/?utm_x=1"),
            "https://a.it/"
        );
        assert_eq!(strip_tracking_params("mailto:a@b.it"), "mailto:a@b.it");
    }
}
