//! Safe rendering of email HTML (`docs/SECURITY.md` §4).
//!
//! 1. `ammonia` keeps an allowlist of tags, attributes and URL schemes.
//! 2. `lol_html` rewrites the clean HTML: remote images become placeholders
//!    (`flymail-img:<message>/<n>`, loaded only through the backend proxy when the user allows
//!    it), also those behind the text (`background`, `url()`), `cid:` images point to the
//!    internal `flymail-cid:` protocol, tracking pixels are marked for [`without_trackers`],
//!    tracking parameters are stripped from links, `style` attributes keep only an allowlist
//!    of CSS properties (ammonia cannot filter them while keeping `<style>` blocks).
//!
//! The result is shown in an iframe without `allow-scripts` and with its own CSP, so even a
//! sanitizer bug could not run code or load anything remote.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::fmt::Write as _;

use lol_html::html_content::{ContentType, Element};
use lol_html::{RewriteStrSettings, element, rewrite_str, text};

/// Bump when the policy changes: stored bodies with an older version are sanitized again.
pub const SANITIZER_VERSION: i64 = 2;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Clean {
    pub html: String,
    /// Remote image URLs, indexed by the `<n>` of their placeholder.
    pub remote_images: Vec<String>,
    /// Tracking pixels, still in `html`: [`without_trackers`] takes them out.
    pub trackers: i64,
}

impl Clean {
    /// The HTML with the addresses of the remote images instead of their placeholders, and
    /// without trackers: for a text that leaves Flymail. `message_id` as in [`clean_html`].
    #[must_use]
    pub fn with_addresses(&self, message_id: i64) -> String {
        let mut out = without_trackers(&self.html).replace(" data-flymail-remote=\"\"", "");
        for (i, url) in self.remote_images.iter().enumerate() {
            out = out
                .replace(
                    &format!("src=\"flymail-img:{message_id}/{i}\""),
                    &format!("src=\"{}\"", escape(url)),
                )
                .replace(
                    &format!("url(flymail-img:{message_id}/{i})"),
                    &format!("url({})", css_address(url)),
                );
        }
        out
    }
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

/// CSS properties kept in `style` attributes. No `position`, no `content`, `behavior` or
/// bindings; `url()` only in [`CSS_WITH_IMAGES`], as a placeholder.
const CSS_PROPERTIES: &[&str] = &[
    "background",
    "background-color",
    "background-image",
    "background-position",
    "background-repeat",
    "background-size",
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

const CSS_WITH_IMAGES: &[&str] = &["background", "background-image"];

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

/// A length in pixels, from an attribute or from CSS.
fn pixels(value: &str) -> Option<f32> {
    value.trim().trim_end_matches("px").trim_end().parse().ok()
}

/// An image nobody can see, there only to tell the sender that the message was opened. When in
/// doubt it is a picture: one missing is worse than an address asked for once more.
fn looks_like_pixel(el: &Element<'_, '_>, src: &str) -> bool {
    let style = el
        .get_attribute("style")
        .map(|s| html_unescape(&s).to_lowercase())
        .unwrap_or_default();
    let rule = |name: &str| {
        declarations(&style)
            .into_iter()
            .filter_map(|d| d.split_once(':'))
            .filter(|(p, _)| p.trim() == name)
            .map(|(_, v)| v.trim().trim_end_matches("!important").trim().to_owned())
            .next_back()
    };
    // The style wins over the attribute, as on the page.
    let size = |name: &str| {
        rule(name)
            .as_deref()
            .and_then(pixels)
            .or_else(|| el.get_attribute(name).as_deref().and_then(pixels))
    };
    let (width, height) = (size("width"), size("height"));
    let small = |n: Option<f32>| n.is_some_and(|n| n <= 2.0);
    if small(width) && small(height) {
        return true;
    }
    if [width, height].into_iter().flatten().any(|n| n > 2.0) {
        return false;
    }
    // Of unknown size: only what is known to follow who reads.
    let path = src.to_lowercase();
    let counts = [
        "/open", "/track", "pixel", "beacon", "/wf/open", "/o.gif", "/e.gif",
    ]
    .iter()
    .any(|p| path.contains(p));
    let hidden = rule("display").is_some_and(|v| v == "none")
        || rule("visibility").is_some_and(|v| v == "hidden")
        || rule("opacity").as_deref().and_then(pixels) == Some(0.0);
    counts && (hidden || host_of(src).is_some_and(|h| is_tracker_host(&h)))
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

/// Rewrites every `url(…)`: `f` gets the address and returns the new one, or `None` for no
/// image at all.
fn map_urls(css: &str, mut f: impl FnMut(&str) -> Option<String>) -> String {
    // ASCII only, so that the positions stay the same.
    let lower = css.to_ascii_lowercase();
    let mut out = String::with_capacity(css.len());
    let mut at = 0;
    while let Some(i) = lower[at..].find("url(") {
        out.push_str(&css[at..at + i]);
        let start = at + i + 4;
        let inner = css[start..].trim_start();
        let skipped = css.len() - start - inner.len();
        let quote = inner.chars().next().filter(|c| matches!(c, '"' | '\''));
        let (address, length) = if let Some(q) = quote {
            match inner[1..].find(q) {
                Some(e) => (&inner[1..=e], e + 2),
                None => ("", inner.len()),
            }
        } else {
            let e = inner.find(')').unwrap_or(inner.len());
            (inner[..e].trim_end(), e)
        };
        match f(address) {
            Some(new) => {
                out.push_str("url(");
                out.push_str(&new);
                out.push(')');
            }
            None => out.push_str("none"),
        }
        let after = start + skipped + length;
        at = css[after..].find(')').map_or(css.len(), |e| after + e + 1);
    }
    out.push_str(&css[at..]);
    out
}

/// An address that can stay in `url(…)` without quotes, inside an attribute too.
pub(crate) fn css_address(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for c in url.trim().chars() {
        if c.is_whitespace() || c.is_control() || matches!(c, '(' | ')' | '"' | '\'' | '\\' | ';') {
            for b in c.to_string().bytes() {
                let _ = write!(out, "%{b:02X}");
            }
        } else if c == '&' {
            out.push_str("&amp;");
        } else {
            out.push(c);
        }
    }
    out
}

/// The declarations of a `style`: a `;` inside quotes or parentheses does not end one.
fn declarations(style: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut depth, mut quote) = (0, 0_u32, None);
    for (i, c) in style.char_indices() {
        match (quote, c) {
            (Some(q), _) if q == c => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth = depth.saturating_sub(1),
            (None, ';') if depth == 0 => {
                out.push(&style[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&style[start..]);
    out
}

const DATA_IMAGES: &[&str] = &[
    "data:image/png",
    "data:image/jpeg",
    "data:image/gif",
    "data:image/webp",
];

/// The images of a message, each known by a number.
struct Images {
    message: i64,
    remote: RefCell<Vec<String>>,
}

impl Images {
    /// The placeholder of a remote image; the same one for the same address.
    fn placeholder(&self, url: &str) -> String {
        let mut list = self.remote.borrow_mut();
        let index = list.iter().position(|u| u == url).unwrap_or_else(|| {
            list.push(url.to_owned());
            list.len() - 1
        });
        format!("flymail-img:{}/{index}", self.message)
    }

    /// An image inside the message.
    fn inline(&self, cid: &str) -> String {
        let cid = cid.trim_matches(['<', '>']);
        let encoded: String = url::form_urlencoded::byte_serialize(cid.as_bytes()).collect();
        format!("flymail-cid:{}/{encoded}", self.message)
    }

    /// An image behind the text.
    fn behind(&self, address: &str) -> Option<String> {
        let address = address.trim();
        let lower = address.to_ascii_lowercase();
        if DATA_IMAGES.iter().any(|p| lower.starts_with(p)) {
            // Base64 has nothing to escape; anything else is not worth the risk.
            return address
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+/=:;,-".contains(c))
                .then(|| address.to_owned());
        }
        if lower.starts_with("cid:") {
            return Some(self.inline(&address[4..]));
        }
        let url = match lower.strip_prefix("//") {
            Some(_) => format!("https:{address}"),
            None => address.to_owned(),
        };
        let parsed = url::Url::parse(&url).ok()?;
        let path = parsed.path().to_ascii_lowercase();
        let font = [".woff", ".woff2", ".ttf", ".otf", ".eot"]
            .iter()
            .any(|e| path.ends_with(e));
        (matches!(parsed.scheme(), "http" | "https") && !font).then(|| self.placeholder(&url))
    }

    /// `<style>` blocks are kept for layout (the iframe CSP stops any remote load anyway), but
    /// `@import`, `expression()` and bindings are removed, and images become placeholders.
    fn clean_css(&self, css: &str) -> String {
        map_urls(css, |u| self.behind(u))
            .split_inclusive(['\n', ';', '}'])
            .filter(|line| {
                let lower = line.to_lowercase();
                ![
                    "@import",
                    "expression(",
                    "behavior:",
                    "-moz-binding",
                    "javascript:",
                    "image-set(",
                ]
                .iter()
                .any(|bad| lower.contains(bad))
            })
            .collect()
    }

    /// Keeps the allowed declarations of a `style` attribute, without `expression()` or tricks
    /// that would escape the filter; `url()` only for the image behind the text.
    fn clean_style_attr(&self, style: &str) -> String {
        declarations(style)
            .into_iter()
            .filter_map(|decl| {
                let (prop, value) = decl.split_once(':')?;
                let prop = prop.trim().to_lowercase();
                let value = value.trim();
                let lower = value.to_lowercase();
                let images = CSS_WITH_IMAGES.contains(&prop.as_str());
                let unsafe_value = [
                    "expression(",
                    "javascript:",
                    "\\",
                    "@import",
                    "behavior",
                    "image-set(",
                    "src(",
                ]
                .iter()
                .any(|bad| lower.contains(bad))
                    || (lower.contains("url(") && !images);
                if unsafe_value || value.is_empty() || !CSS_PROPERTIES.contains(&prop.as_str()) {
                    return None;
                }
                let value = if images {
                    map_urls(value, |u| self.behind(u))
                } else {
                    value.to_owned()
                };
                Some(format!("{prop}:{value}"))
            })
            .collect::<Vec<_>>()
            .join(";")
    }
}

/// Takes out the tracking pixels that [`clean_html`] marked.
#[must_use]
pub fn without_trackers(html: &str) -> Cow<'_, str> {
    if !html.contains(TRACKER) {
        return Cow::Borrowed(html);
    }
    let kept = rewrite_str(
        html,
        RewriteStrSettings {
            element_content_handlers: vec![element!("img[data-flymail-tracker]", |el| {
                el.remove();
                Ok(())
            })],
            ..RewriteStrSettings::new()
        },
    );
    // Unreachable in practice, as below: without their address they ask for nothing.
    Cow::Owned(kept.unwrap_or_else(|_| html.replace("flymail-img:", "")))
}

const TRACKER: &str = "data-flymail-tracker";

fn with_scheme(url: &str) -> Option<Cow<'_, str>> {
    url.starts_with("//")
        .then(|| Cow::Owned(format!("https:{url}")))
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
        .add_tag_attributes("table", ["background"])
        .add_tag_attributes("tr", ["background"])
        .add_tag_attributes("td", ["background"])
        .add_tag_attributes("th", ["background"])
        .add_tag_attributes("ol", ["start", "type"])
        .add_tag_attributes("time", ["datetime"])
        .url_schemes(
            ["http", "https", "mailto", "tel", "cid", "data"]
                .into_iter()
                .collect(),
        )
        // `//cdn.example.com/a.png` is as good as any other; the rest leads nowhere.
        .url_relative(ammonia::UrlRelative::Custom(Box::new(with_scheme)))
        .link_rel(Some("noopener noreferrer"))
        .strip_comments(true)
        .clean_content_tags(
            ["script", "noscript", "title", "head", "template"]
                .into_iter()
                .collect(),
        )
        .attribute_filter(|element, attribute, value| {
            match (element, attribute) {
                // Only image data URIs, never `data:text/html`.
                (_, "src" | "href") if value.trim_start().to_lowercase().starts_with("data:") => {
                    let v = value.trim_start().to_lowercase();
                    (attribute == "src" && DATA_IMAGES.iter().any(|p| v.starts_with(p)))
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
    let images = Images {
        message: message_id,
        remote: RefCell::default(),
    };
    let trackers = Cell::new(0_i64);
    let rewritten = rewrite_str(
        &safe,
        RewriteStrSettings {
            element_content_handlers: vec![
                element!("img[src]", |el| {
                    let src = html_unescape(&el.get_attribute("src").unwrap_or_default());
                    let src = src.trim();
                    let lower = src.to_lowercase();
                    if lower.starts_with("cid:") {
                        el.set_attribute("src", &images.inline(&src[4..]))?;
                    } else if lower.starts_with("http://") || lower.starts_with("https://") {
                        if looks_like_pixel(el, src) {
                            trackers.set(trackers.get() + 1);
                            el.set_attribute(TRACKER, "")?;
                        }
                        el.set_attribute("src", &images.placeholder(src))?;
                        el.set_attribute("data-flymail-remote", "")?;
                    }
                    Ok(())
                }),
                element!("a[href]", |el| {
                    let href = html_unescape(&el.get_attribute("href").unwrap_or_default());
                    if href.starts_with("http://") || href.starts_with("https://") {
                        el.set_attribute("href", &attr_escape(&strip_tracking_params(&href)))?;
                    }
                    el.set_attribute("target", "_blank")?;
                    Ok(())
                }),
                element!("[style], [background]", |el| {
                    let style = html_unescape(&el.get_attribute("style").unwrap_or_default());
                    let mut style = images.clean_style_attr(&style);
                    if let Some(address) = el.get_attribute("background") {
                        el.remove_attribute("background");
                        // The style wins, as on the page.
                        if !style.contains("url(")
                            && let Some(image) = images.behind(&html_unescape(&address))
                        {
                            let more = format!("background-image:url({image})");
                            style = if style.is_empty() {
                                more
                            } else {
                                format!("{style};{more}")
                            };
                        }
                    }
                    if style.is_empty() {
                        el.remove_attribute("style");
                    } else {
                        el.set_attribute("style", &attr_escape(&style))?;
                    }
                    Ok(())
                }),
                text!("style", |t| {
                    let cleaned = images.clean_css(t.as_str());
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
    Clean {
        html: rewritten,
        remote_images: images.remote.into_inner(),
        trackers: trackers.get(),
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
        let banner = clean
            .remote_images
            .iter()
            .position(|u| u == "https://cdn.shop.it/banner.jpg")
            .unwrap();
        assert!(
            clean
                .html
                .contains(&format!("src=\"flymail-img:42/{banner}\""))
        );
        assert!(clean.html.contains("data:image/png;base64"));
        // The banner appears twice but is fetched once.
        let copies = clean.remote_images.iter().filter(|u| u.contains("banner"));
        assert_eq!(copies.count(), 1);
        assert_eq!(clean.trackers, 2);
        assert!(!without_trackers(&clean.html).contains("data-flymail-tracker"));
        assert!(h.contains("noopener noreferrer"));
    }

    #[test]
    fn images_behind_the_text_are_kept() {
        let html = r#"<style>@font-face{src:url(https://f.it/a.woff2)}
.hero{background:#fff url('https://cdn.it/hero.jpg') no-repeat;color:red}</style>
<table background="//cdn.it/paper.png"><tr>
<td style="background-image:url(&quot;https://cdn.it/a(1).png?x=1&amp;y=2&quot;);color:#fff">a</td>
<td style="background:#102030;padding:4px">b</td>
<td style="background:url(data:image/png;base64,iVBO=) #eee">c</td>
<td style="background:url(cid:logo@x)">d</td>
<td style="background:url(javascript:alert(1));list-style:url(https://cdn.it/no.png)">e</td>
<td style="background:url('https://cdn.it/open">f</td></tr></table>
<img src="//cdn.it/logo.png">"#;
        let clean = clean_html(html, 7);
        let h = &clean.html;
        assert_eq!(
            clean.remote_images,
            [
                "https://cdn.it/hero.jpg",
                "https://cdn.it/paper.png",
                "https://cdn.it/a(1).png?x=1&y=2",
                "https://cdn.it/logo.png",
            ],
            "{h}"
        );
        assert!(
            h.contains("background:#fff url(flymail-img:7/0) no-repeat;color:red"),
            "{h}"
        );
        assert!(
            h.contains("style=\"background-image:url(flymail-img:7/1)\""),
            "{h}"
        );
        assert!(
            h.contains("background-image:url(flymail-img:7/2);color:#fff"),
            "{h}"
        );
        assert!(h.contains("background:#102030;padding:4px"), "{h}");
        assert!(h.contains("url(data:image/png;base64,iVBO=) #eee"), "{h}");
        assert!(h.contains("url(flymail-cid:7/logo%40x)"), "{h}");
        assert!(!h.contains("woff") && !h.contains("javascript") && !h.contains("no.png"));
        let sent = clean.with_addresses(7);
        assert!(
            sent.contains("url(https://cdn.it/a%281%29.png?x=1&amp;y=2)"),
            "{sent}"
        );
        assert!(sent.contains("src=\"https://cdn.it/logo.png\""), "{sent}");
        assert!(!sent.contains("flymail-img"), "{sent}");
    }

    #[test]
    fn only_what_nobody_sees_is_a_tracker() {
        let trackers = |img: &str| clean_html(img, 1).trackers;
        for pixel in [
            r#"<img src="https://a.it/x.gif" width="1" height="1">"#,
            r#"<img src="https://a.it/x.gif" style="width:1px !important;height:1px">"#,
            r#"<img src="https://u1.ct.sendgrid.net/wf/open?upn=a">"#,
            r#"<img src="https://a.it/pixel?u=1" style="display:none">"#,
        ] {
            assert_eq!(trackers(pixel), 1, "{pixel}");
        }
        for picture in [
            // Shown only on phones, or only on computers.
            r#"<img src="https://a.it/phone.png" style="display:none">"#,
            r#"<img src="https://a.it/line.gif" width="600" height="1">"#,
            r#"<img src="https://img.mailchimp.com/pixel-art/open.png" width="600">"#,
            r#"<img src="https://a.it/opening/track.jpg">"#,
            r#"<img src="https://a.it/a.png" width="1" height="1" style="width:100%;height:80px">"#,
        ] {
            assert_eq!(trackers(picture), 0, "{picture}");
        }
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
