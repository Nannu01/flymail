//! Sender pictures from the network (`docs/ARCHITECTURE.md` §4.8, `docs/SECURITY.md` §4.1).
//!
//! People: Gravatar, then Libravatar, by the SHA-256 of the address. Companies and services:
//! the BIMI logo in their DNS, then the icon of their site. Whatever arrives is decoded here
//! and encoded again as a 96×96 WebP: the original bytes never reach the WebView.

use std::fmt::Write as _;
use std::io::Cursor;
use std::time::Duration;

use flymail_core::settings::AvatarSources;
use flymail_net::{Fetched, Untrusted};
use hickory_resolver::TokioResolver;
use hickory_resolver::proto::rr::RData;
use image::codecs::webp::WebPEncoder;
use image::{DynamicImage, GenericImageView, ImageReader, Limits, Rgba, RgbaImage, imageops};
use resvg::{tiny_skia, usvg};
use sha2::{Digest, Sha256};
use url::Url;

/// Side of the stored picture, in pixels.
pub const SIZE: u32 = 96;
/// Smaller icons look bad enlarged: better the initials.
const MIN_ICON: u32 = 32;
const MAX_IMAGE_BYTES: usize = 2 * 1024 * 1024;
const MAX_PAGE_BYTES: usize = 2 * 1024 * 1024;
const MAX_SVG_BYTES: usize = 256 * 1024;
/// `<use>` elements that reference each other multiply; a logo needs very few.
const MAX_SVG_USES: usize = 16;
const RENDER_TIMEOUT: Duration = Duration::from_secs(5);
const IMAGES: &str = "image/webp,image/png,image/jpeg,image/*;q=0.8";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Gravatar,
    Libravatar,
    Bimi,
    Favicon,
}

impl Source {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gravatar => "gravatar",
            Self::Libravatar => "libravatar",
            Self::Bimi => "bimi",
            Self::Favicon => "favicon",
        }
    }
}

#[derive(Debug, Clone)]
pub enum Lookup {
    Found {
        source: Source,
        webp: Vec<u8>,
    },
    /// Every service answered and none has a picture.
    None,
    /// At least one did not answer: do not remember it as "none".
    Unavailable,
}

/// Addresses of the services; tests point them at a local server.
#[derive(Debug, Clone)]
struct Services {
    gravatar: String,
    libravatar: String,
    /// `https` in the app.
    site_scheme: &'static str,
}

#[derive(Debug)]
pub struct AvatarFetcher {
    http: Untrusted,
    /// `None` if the system DNS configuration cannot be read: BIMI and federated Libravatar
    /// servers are skipped.
    dns: Option<TokioResolver>,
    services: Services,
}

impl AvatarFetcher {
    #[must_use]
    pub fn new() -> Self {
        let dns = TokioResolver::builder_tokio()
            .and_then(hickory_resolver::ResolverBuilder::build)
            .map_err(|e| tracing::warn!(error = %e, "no DNS resolver for sender logos"))
            .ok();
        Self {
            http: Untrusted::new(),
            dns,
            services: Services {
                gravatar: "https://gravatar.com/avatar/".into(),
                libravatar: "https://seccdn.libravatar.org/avatar/".into(),
                site_scheme: "https",
            },
        }
    }

    /// The picture of a person's address.
    ///
    /// `federated` allows asking the DNS of the address's own domain for its Libravatar
    /// server. Not for automatic senders: a unique subdomain per recipient would tell the
    /// sender that the message was seen.
    pub async fn person(&self, email: &str, sources: AvatarSources, federated: bool) -> Lookup {
        let email = email.trim().to_lowercase();
        let hash = sha256_hex(&email);
        let mut failed = false;
        if sources.gravatar {
            let url = format!("{}{hash}?s={SIZE}&d=404", self.services.gravatar);
            match self.picture(&url, Source::Gravatar, Fit::Cover).await {
                Lookup::None => {}
                Lookup::Unavailable => failed = true,
                found @ Lookup::Found { .. } => return found,
            }
        }
        if sources.libravatar {
            let own = if federated {
                self.libravatar_server(&email).await
            } else {
                None
            };
            let base = own.as_deref().unwrap_or(&self.services.libravatar);
            let url = format!("{base}{hash}?s={SIZE}&d=404");
            match self.picture(&url, Source::Libravatar, Fit::Cover).await {
                Lookup::None => {}
                Lookup::Unavailable => failed = true,
                found @ Lookup::Found { .. } => return found,
            }
        }
        if failed {
            Lookup::Unavailable
        } else {
            Lookup::None
        }
    }

    /// The logo of an organization; `domain` comes from [`brand_domain`].
    pub async fn brand(&self, domain: &str, sources: AvatarSources) -> Lookup {
        let mut failed = false;
        if sources.bimi {
            match self.bimi(domain).await {
                Lookup::None => {}
                Lookup::Unavailable => failed = true,
                found @ Lookup::Found { .. } => return found,
            }
        }
        if sources.favicon {
            match self.site_icon(domain).await {
                Lookup::None => {}
                Lookup::Unavailable => failed = true,
                found @ Lookup::Found { .. } => return found,
            }
        }
        if failed {
            Lookup::Unavailable
        } else {
            Lookup::None
        }
    }

    /// The icon of a site: the usual files first, then the ones its home page declares. Some
    /// organizations answer only on `www`.
    async fn site_icon(&self, domain: &str) -> Lookup {
        let scheme = self.services.site_scheme;
        let mut answered = false;
        for host in [domain.to_owned(), format!("www.{domain}")] {
            for file in ["apple-touch-icon.png", "favicon.ico"] {
                let url = format!("{scheme}://{host}/{file}");
                if Url::parse(&url).is_err() {
                    break;
                }
                match self.picture(&url, Source::Favicon, Fit::Contain).await {
                    Lookup::None => answered = true,
                    // The host does not answer: no point in asking it for the other files.
                    Lookup::Unavailable => break,
                    found @ Lookup::Found { .. } => return found,
                }
            }
        }
        for host in [domain.to_owned(), format!("www.{domain}")] {
            let Ok(url) = Url::parse(&format!("{scheme}://{host}/")) else {
                continue;
            };
            let Fetched::Ok { bytes, url, .. } =
                self.http.get(url, "text/html", MAX_PAGE_BYTES).await
            else {
                continue;
            };
            for icon in declared_icons(&bytes, &url).into_iter().take(3) {
                let found = self
                    .picture(icon.as_str(), Source::Favicon, Fit::Contain)
                    .await;
                if matches!(found, Lookup::Found { .. }) {
                    return found;
                }
            }
            break;
        }
        if answered {
            Lookup::None
        } else {
            Lookup::Unavailable
        }
    }

    async fn picture(&self, url: &str, source: Source, fit: Fit) -> Lookup {
        let Ok(url) = Url::parse(url) else {
            return Lookup::None;
        };
        match self.http.get(url, IMAGES, MAX_IMAGE_BYTES).await {
            Fetched::Ok { bytes, .. } => {
                render(source, move || {
                    decode(&bytes).and_then(|i| normalize(&i, fit))
                })
                .await
            }
            Fetched::Missing => Lookup::None,
            Fetched::Failed => Lookup::Unavailable,
        }
    }

    async fn bimi(&self, domain: &str) -> Lookup {
        let Some(dns) = &self.dns else {
            return Lookup::None;
        };
        let answer = match dns.txt_lookup(format!("default._bimi.{domain}.")).await {
            Ok(a) => a,
            Err(e) if e.is_no_records_found() || e.is_nx_domain() => return Lookup::None,
            Err(_) => return Lookup::Unavailable,
        };
        let logo = answer.answers().iter().find_map(|r| match &r.data {
            RData::TXT(txt) => {
                let bytes: Vec<u8> = txt
                    .txt_data
                    .iter()
                    .flat_map(|p| p.iter().copied())
                    .collect();
                bimi_logo(&String::from_utf8_lossy(&bytes))
            }
            _ => None,
        });
        let Some(logo) = logo else {
            return Lookup::None;
        };
        match self.http.get(logo, "image/svg+xml", MAX_SVG_BYTES).await {
            Fetched::Ok { bytes, .. } => {
                render(Source::Bimi, move || {
                    rasterize(&bytes).and_then(|i| normalize(&i, Fit::Contain))
                })
                .await
            }
            Fetched::Missing => Lookup::None,
            Fetched::Failed => Lookup::Unavailable,
        }
    }

    /// The Libravatar server a domain runs for its own addresses, from its SRV record.
    async fn libravatar_server(&self, email: &str) -> Option<String> {
        let domain = email.rsplit_once('@')?.1;
        if is_mailbox_provider(domain) {
            return None;
        }
        let answer = self
            .dns
            .as_ref()?
            .srv_lookup(format!("_avatars-sec._tcp.{domain}."))
            .await
            .ok()?;
        let srv = answer
            .answers()
            .iter()
            .filter_map(|r| match &r.data {
                RData::SRV(s) => Some(s),
                _ => None,
            })
            .min_by_key(|s| s.priority)?;
        let host = srv.target.to_utf8();
        let host = host.trim_end_matches('.');
        (!host.is_empty()).then(|| format!("https://{host}:{}/avatar/", srv.port))
    }
}

impl Default for AvatarFetcher {
    fn default() -> Self {
        Self::new()
    }
}

/// Decoding runs off the async threads, and a file built to be slow does not hold a slot.
async fn render(source: Source, work: impl FnOnce() -> Option<Vec<u8>> + Send + 'static) -> Lookup {
    match tokio::time::timeout(RENDER_TIMEOUT, tokio::task::spawn_blocking(work)).await {
        Ok(Ok(Some(webp))) => Lookup::Found { source, webp },
        _ => Lookup::None,
    }
}

fn sha256_hex(s: &str) -> String {
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(s.as_bytes()) {
        let _ = write!(out, "{b:02x}");
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Domains

/// Domains where everyone can open a mailbox: their logo is the provider's, not the sender's.
const MAILBOX_PROVIDERS: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "outlook.it",
    "hotmail.com",
    "hotmail.it",
    "live.com",
    "live.it",
    "msn.com",
    "icloud.com",
    "me.com",
    "mac.com",
    "yahoo.com",
    "yahoo.it",
    "ymail.com",
    "aol.com",
    "proton.me",
    "protonmail.com",
    "pm.me",
    "gmx.com",
    "gmx.net",
    "gmx.de",
    "web.de",
    "mail.com",
    "zoho.com",
    "fastmail.com",
    "tutanota.com",
    "tuta.com",
    "libero.it",
    "virgilio.it",
    "iol.it",
    "inwind.it",
    "blu.it",
    "giallo.it",
    "tim.it",
    "alice.it",
    "tin.it",
    "tiscali.it",
    "fastwebnet.it",
    "email.it",
    "teletu.it",
    "vodafone.it",
    "aruba.it",
    "pec.it",
    "legalmail.it",
    "arubapec.it",
    "studenti.polito.it",
    "yandex.ru",
    "mail.ru",
    "qq.com",
    "163.com",
];

fn is_mailbox_provider(domain: &str) -> bool {
    MAILBOX_PROVIDERS.contains(&domain)
}

/// The domain whose logo stands for an address: the registrable one (`amazon.it` for
/// `noreply@mail.amazon.it`), never a subdomain, which could be unique to the recipient.
#[must_use]
pub fn brand_domain(email: &str) -> Option<String> {
    let domain = email.trim().rsplit_once('@')?.1.to_lowercase();
    let registrable = psl::domain(domain.as_bytes())?;
    // Unknown suffixes (`router.lan`) are not sites on the Internet.
    if !registrable.suffix().is_known() {
        return None;
    }
    let registrable = std::str::from_utf8(registrable.as_bytes()).ok()?.to_owned();
    let valid = registrable
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'));
    (valid && !is_mailbox_provider(&domain) && !is_mailbox_provider(&registrable))
        .then_some(registrable)
}

/// The icons a page declares with `<link rel="…icon…">`: the large ones for phones first.
fn declared_icons(html: &[u8], page: &Url) -> Vec<Url> {
    let mut icons: Vec<(bool, Url)> = Vec::new();
    let mut rewriter = lol_html::HtmlRewriter::new(
        lol_html::Settings {
            element_content_handlers: vec![lol_html::element!("link[rel][href]", |el| {
                let rel = el.get_attribute("rel").unwrap_or_default().to_lowercase();
                let touch = rel.starts_with("apple-touch-icon");
                if (touch || rel.split_whitespace().any(|r| r == "icon"))
                    && let Some(url) = el
                        .get_attribute("href")
                        .and_then(|h| page.join(h.replace("&amp;", "&").trim()).ok())
                {
                    icons.push((!touch, url));
                }
                Ok(())
            })],
            ..lol_html::Settings::new()
        },
        |_: &[u8]| {},
    );
    // A broken page still gives the icons found before the error.
    let _ = rewriter.write(html).and_then(|()| rewriter.end());
    icons.sort_by_key(|(plain, _)| *plain);
    icons.into_iter().map(|(_, url)| url).collect()
}

/// The logo address in a BIMI record: `v=BIMI1; l=https://…/logo.svg; a=…`.
fn bimi_logo(record: &str) -> Option<Url> {
    let mut tags = record.split(';').filter_map(|t| t.trim().split_once('='));
    let (k, v) = tags.next()?;
    if !(k.trim().eq_ignore_ascii_case("v") && v.trim().eq_ignore_ascii_case("BIMI1")) {
        return None;
    }
    let (_, logo) = tags.find(|(k, _)| k.trim().eq_ignore_ascii_case("l"))?;
    Url::parse(logo.trim())
        .ok()
        .filter(|u| u.scheme() == "https")
}

// ---------------------------------------------------------------------------------------------
// Pictures

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fit {
    /// Fill the square, cropping: photos.
    Cover,
    /// The whole picture on white: logos, often transparent and made for a light page.
    Contain,
}

fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    (image.width() >= MIN_ICON && image.height() >= MIN_ICON).then_some(image)
}

/// A picture the user has (a contact's, their own), ready to be stored.
pub async fn photo(bytes: Vec<u8>) -> Option<Vec<u8>> {
    tokio::task::spawn_blocking(move || normalize(&decode(&bytes)?, Fit::Cover))
        .await
        .ok()?
}

/// Side of a logo without a background, so that its corners stay inside the circle.
const LOGO_SIZE: u32 = 70;

fn is_see_through(image: &DynamicImage) -> bool {
    let (w, h) = (image.width() - 1, image.height() - 1);
    [(0, 0), (w, 0), (0, h), (w, h)]
        .iter()
        .any(|&(x, y)| image.get_pixel(x, y)[3] < 250)
}

fn normalize(image: &DynamicImage, fit: Fit) -> Option<Vec<u8>> {
    let square: RgbaImage = match fit {
        Fit::Cover => image
            .resize_to_fill(SIZE, SIZE, imageops::FilterType::Lanczos3)
            .to_rgba8(),
        Fit::Contain => {
            // Pictures are shown in a circle: a full square loses only its corners, while a
            // drawing on nothing, or an oblong one, must shrink to stay whole.
            let whole = image.width() == image.height() && !is_see_through(image);
            let side = if whole { SIZE } else { LOGO_SIZE };
            let logo = image
                .resize(side, side, imageops::FilterType::Lanczos3)
                .to_rgba8();
            let mut canvas = RgbaImage::from_pixel(SIZE, SIZE, Rgba([255, 255, 255, 255]));
            let x = i64::from((SIZE - logo.width()) / 2);
            let y = i64::from((SIZE - logo.height()) / 2);
            imageops::overlay(&mut canvas, &logo, x, y);
            canvas
        }
    };
    let mut out = Vec::new();
    square
        .write_with_encoder(WebPEncoder::new_lossless(&mut out))
        .ok()?;
    Some(out)
}

/// Draws an SVG logo. The renderer runs no script; here it also gets no files, no network,
/// no embedded pictures and no entities.
fn rasterize(svg: &[u8]) -> Option<DynamicImage> {
    let text = std::str::from_utf8(svg).ok()?;
    if text.contains("<!ENTITY") || text.matches("<use").count() > MAX_SVG_USES {
        return None;
    }
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    let tree = usvg::Tree::from_str(text, &usvg::Options::default(), &resolvers).ok()?;
    // Twice the final size, then a good downscale: crisp edges.
    #[allow(clippy::cast_precision_loss, reason = "192 is exact")]
    let side = (SIZE * 2) as f32;
    let scale = (side / tree.size().width()).min(side / tree.size().height());
    let mut pixmap = tiny_skia::Pixmap::new(SIZE * 2, SIZE * 2)?;
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(
        (side - tree.size().width() * scale) / 2.0,
        (side - tree.size().height() * scale) / 2.0,
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let rgba: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    RgbaImage::from_raw(SIZE * 2, SIZE * 2, rgba).map(DynamicImage::ImageRgba8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const ALL: AvatarSources = AvatarSources {
        gravatar: true,
        libravatar: true,
        bimi: true,
        favicon: true,
    };

    fn png(w: u32, h: u32, color: [u8; 4]) -> Vec<u8> {
        let mut out = Vec::new();
        RgbaImage::from_pixel(w, h, Rgba(color))
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    fn fetcher(server: &MockServer) -> AvatarFetcher {
        AvatarFetcher {
            http: Untrusted::reaching_private_addresses(),
            dns: None,
            services: Services {
                gravatar: format!("{}/gravatar/", server.uri()),
                libravatar: format!("{}/libravatar/", server.uri()),
                site_scheme: "http",
            },
        }
    }

    #[test]
    fn brands_are_registrable_domains_only() {
        let d = |e: &str| brand_domain(e);
        assert_eq!(d("noreply@mail.Amazon.it").as_deref(), Some("amazon.it"));
        assert_eq!(
            d("x@user-123.track.shop.co.uk").as_deref(),
            Some("shop.co.uk")
        );
        assert_eq!(d("a@gmail.com"), None);
        assert_eq!(d("s1@studenti.polito.it"), None);
        assert_eq!(d("segreteria@polito.it").as_deref(), Some("polito.it"));
        assert_eq!(d("a@localhost"), None);
        assert_eq!(d("a@nas.lan"), None);
        assert_eq!(d("a@127.0.0.1"), None);
        assert_eq!(d("no-at-sign"), None);
    }

    #[test]
    fn bimi_records() {
        let logo = |r: &str| bimi_logo(r).map(|u| u.to_string());
        assert_eq!(
            logo("v=BIMI1; l=https://x.it/logo.svg; a=https://x.it/v.pem").as_deref(),
            Some("https://x.it/logo.svg")
        );
        assert_eq!(logo("v=BIMI1; l=; a="), None);
        assert_eq!(logo("v=BIMI1; l=http://x.it/logo.svg"), None);
        assert_eq!(logo("v=spf1 l=https://x.it/logo.svg"), None);
    }

    #[test]
    fn pictures_become_small_webp() {
        for fit in [Fit::Cover, Fit::Contain] {
            let image = decode(&png(200, 100, [10, 200, 30, 255])).unwrap();
            let webp = normalize(&image, fit).unwrap();
            assert!(webp.starts_with(b"RIFF"));
            let out = image::load_from_memory(&webp).unwrap().to_rgba8();
            assert_eq!(out.dimensions(), (SIZE, SIZE));
            let corner = if fit == Fit::Cover {
                [10, 200, 30, 255]
            } else {
                [255; 4]
            };
            assert_eq!(out.get_pixel(0, 0).0, corner);
            assert_eq!(out.get_pixel(48, 48).0, [10, 200, 30, 255]);
        }
        assert!(decode(&png(16, 16, [0; 4])).is_none(), "too small");
        assert!(decode(b"<html>not found</html>").is_none());
    }

    #[test]
    fn svg_logos_are_drawn_without_external_resources() {
        let red = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <rect width="10" height="10" fill="#ff0000"/></svg>"##;
        let image = rasterize(red).unwrap().to_rgba8();
        assert_eq!(image.get_pixel(96, 96).0, [255, 0, 0, 255]);

        // A file on disk referenced by the logo is not read.
        let dir = std::env::temp_dir().join(format!("flymail-avatar-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("secret.png");
        std::fs::write(&file, png(64, 64, [0, 0, 255, 255])).unwrap();
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
               <image href="{}" width="10" height="10"/></svg>"#,
            file.display()
        );
        let drawn = rasterize(svg.as_bytes()).map(|i| i.to_rgba8().get_pixel(96, 96).0);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(matches!(drawn, None | Some([0, 0, 0, 0])));

        let bomb = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\">{}</svg>",
            "<use href=\"#a\"/>".repeat(17)
        );
        assert!(rasterize(bomb.as_bytes()).is_none());
        assert!(rasterize(b"<!DOCTYPE svg [<!ENTITY a \"b\">]><svg/>").is_none());
    }

    #[tokio::test]
    async fn services_are_asked_in_order_and_only_if_enabled() {
        let server = MockServer::start().await;
        let hash = sha256_hex("anna@example.org");
        Mock::given(path(format!("/gravatar/{hash}")))
            .and(query_param("d", "404"))
            .respond_with(ResponseTemplate::new(404))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(path(format!("/libravatar/{hash}")))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(png(96, 96, [1, 2, 3, 255])))
            .expect(2)
            .mount(&server)
            .await;
        let f = fetcher(&server);
        let found = f.person(" Anna@example.org", ALL, true).await;
        assert!(matches!(
            found,
            Lookup::Found {
                source: Source::Libravatar,
                ..
            }
        ));
        // Gravatar off: it receives nothing more (`expect(1)`).
        let no_gravatar = AvatarSources {
            gravatar: false,
            ..ALL
        };
        f.person("anna@example.org", no_gravatar, true).await;
        // Everything off: nobody is asked.
        let none = AvatarSources {
            gravatar: false,
            libravatar: false,
            bimi: false,
            favicon: false,
        };
        assert!(matches!(
            f.person("anna@example.org", none, true).await,
            Lookup::None
        ));
        assert!(matches!(f.brand("example.org", none).await, Lookup::None));
    }

    #[test]
    fn icons_declared_by_a_page() {
        let page = Url::parse("https://www.polito.it/it/").unwrap();
        let html = br#"<html><head><link rel="stylesheet" href="/a.css">
            <link rel="shortcut icon" href="/themes/x/favicon.ico?a=1&amp;b=2">
            <link rel="apple-touch-icon" sizes="180x180" href="big.png">"#;
        let urls: Vec<String> = declared_icons(html, &page)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            urls,
            [
                "https://www.polito.it/it/big.png",
                "https://www.polito.it/themes/x/favicon.ico?a=1&b=2"
            ]
        );
    }

    #[tokio::test]
    async fn a_service_that_is_down_is_not_a_missing_picture() {
        let server = MockServer::start().await;
        Mock::given(wiremock::matchers::any())
            .respond_with(ResponseTemplate::new(503))
            .mount(&server)
            .await;
        let f = fetcher(&server);
        let host = server.address().to_string();
        assert!(matches!(f.brand(&host, ALL).await, Lookup::Unavailable));
    }
}
