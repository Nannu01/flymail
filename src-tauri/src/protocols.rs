//! The app's own URL schemes for images inside messages (`docs/SECURITY.md` §4):
//!
//! - `flymail-img://localhost/<message>/<n>`: the n-th remote image of a message, fetched by
//!   the backend (no cookies, no referrer) and only if the user allowed it;
//! - `flymail-cid://localhost/<message>/<content-id>`: an inline image of the message;
//! - `flymail-att://localhost/<attachment>`: an image attachment, for previews;
//! - `flymail-avatar://localhost/<address>`: the picture of a sender, from the cache or from
//!   the services enabled in the settings.
//!
//! The WebView never contacts a remote server itself.

use std::borrow::Cow;
use std::sync::LazyLock;
use std::time::Duration;

use flymail_core::mail::AttachmentKind;
use flymail_core::settings::RemoteImages;
use flymail_net::{Fetched, Untrusted};
use flymail_store::mail as repo;
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{AppHandle, Manager, Runtime, UriSchemeContext, UriSchemeResponder};

use crate::commands::mail::attachment_bytes;
use crate::state::AppState;

/// Remote images larger than this are not shown.
const MAX_REMOTE_IMAGE: usize = 25 * 1024 * 1024;
/// A server that did not answer is asked once more, after this.
const RETRY_AFTER: Duration = Duration::from_millis(700);

type Reply = Response<Cow<'static, [u8]>>;

fn status(code: StatusCode) -> Reply {
    Response::builder()
        .status(code)
        .body(Cow::Borrowed(&[][..]))
        .unwrap_or_default()
}

fn image(bytes: Vec<u8>, mime: &str) -> Reply {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "private, max-age=3600")
        .header("X-Content-Type-Options", "nosniff")
        .body(Cow::Owned(bytes))
        .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR))
}

/// Only raster images: SVG and anything else are refused, so a "picture" can never be a
/// document with links, scripts or forms.
fn safe_image_type(mime: &str) -> Option<&'static str> {
    let mime = mime
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    Some(match mime.as_str() {
        "image/png" => "image/png",
        "image/jpeg" | "image/jpg" | "image/pjpeg" => "image/jpeg",
        "image/gif" => "image/gif",
        "image/webp" => "image/webp",
        "image/avif" => "image/avif",
        "image/bmp" => "image/bmp",
        "image/x-icon" | "image/vnd.microsoft.icon" => "image/x-icon",
        "image/heic" => "image/heic",
        _ => return None,
    })
}

/// Recognizes the image format from its first bytes (servers often send a wrong type).
fn sniff(bytes: &[u8]) -> Option<&'static str> {
    Some(match bytes {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "image/webp",
        [b'B', b'M', ..] => "image/bmp",
        [0, 0, 1, 0, ..] => "image/x-icon",
        [
            _,
            _,
            _,
            _,
            b'f',
            b't',
            b'y',
            b'p',
            b'a',
            b'v',
            b'i',
            b'f',
            ..,
        ] => "image/avif",
        [
            _,
            _,
            _,
            _,
            b'f',
            b't',
            b'y',
            b'p',
            b'h',
            b'e',
            b'i',
            b'c',
            ..,
        ] => "image/heic",
        _ => return None,
    })
}

/// `/42/rest` → `(42, "rest")`.
fn split_path(path: &str) -> Option<(i64, String)> {
    let path = path.trim_start_matches('/');
    let (first, rest) = path.split_once('/').unwrap_or((path, ""));
    Some((first.parse().ok()?, rest.to_owned()))
}

pub fn register<R: Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    builder
        .register_asynchronous_uri_scheme_protocol("flymail-img", |ctx, req, responder| {
            spawn(ctx, req, responder, remote_image);
        })
        .register_asynchronous_uri_scheme_protocol("flymail-cid", |ctx, req, responder| {
            spawn(ctx, req, responder, inline_image);
        })
        .register_asynchronous_uri_scheme_protocol("flymail-att", |ctx, req, responder| {
            spawn(ctx, req, responder, attachment_image);
        })
        .register_asynchronous_uri_scheme_protocol("flymail-avatar", |ctx, req, responder| {
            spawn(ctx, req, responder, avatar);
        })
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "the signature Tauri's protocol callback hands over"
)]
fn spawn<R: Runtime, F, Fut>(
    ctx: UriSchemeContext<'_, R>,
    req: Request<Vec<u8>>,
    responder: UriSchemeResponder,
    handler: F,
) where
    F: FnOnce(AppHandle<R>, String) -> Fut + Send + 'static,
    Fut: Future<Output = Reply> + Send + 'static,
{
    let app = ctx.app_handle().clone();
    let path = req.uri().path().to_owned();
    tauri::async_runtime::spawn(async move {
        responder.respond(handler(app, path).await);
    });
}

async fn remote_image<R: Runtime>(app: AppHandle<R>, path: String) -> Reply {
    let state = app.state::<AppState>();
    let Some((message, n)) = split_path(&path) else {
        return status(StatusCode::BAD_REQUEST);
    };
    let Ok(n) = n.parse::<usize>() else {
        return status(StatusCode::BAD_REQUEST);
    };
    let Ok(store) = state.store() else {
        return status(StatusCode::SERVICE_UNAVAILABLE);
    };
    let store = store.clone();
    let looked_up = store
        .read(move |c| {
            let Some(m) = repo::get_message(c, message)? else {
                return Ok(None);
            };
            let sender = m.from.map(|a| a.email).unwrap_or_default();
            let always =
                flymail_store::settings::load(c)?.privacy.remote_images == RemoteImages::Allow;
            let allowed = always || repo::remote_content_allowed(c, &sender)?;
            let url = repo::get_body(c, message)?.and_then(|b| b.remote_images.get(n).cloned());
            Ok(Some((allowed, url)))
        })
        .await;
    let Ok(Some((allowed, Some(url)))) = looked_up else {
        return status(StatusCode::NOT_FOUND);
    };
    let once = state
        .images_once
        .lock()
        .map(|s| s.contains(&message))
        .unwrap_or(false);
    if !allowed && !once {
        return status(StatusCode::FORBIDDEN);
    }
    let Ok(url) = url::Url::parse(&url) else {
        return status(StatusCode::BAD_REQUEST);
    };
    match fetch_remote(url).await {
        Some((bytes, mime)) => image(bytes, mime),
        None => status(StatusCode::BAD_GATEWAY),
    }
}

/// The address comes from the message, so it goes through the client that only reaches the
/// public Internet.
async fn fetch_remote(url: url::Url) -> Option<(Vec<u8>, &'static str)> {
    static CLIENT: LazyLock<Untrusted> = LazyLock::new(Untrusted::new);
    let accept = "image/avif,image/webp,image/png,image/*;q=0.8,*/*;q=0.5";
    let mut fetched = CLIENT.get(url.clone(), accept, MAX_REMOTE_IMAGE).await;
    if matches!(fetched, Fetched::Failed) {
        tokio::time::sleep(RETRY_AFTER).await;
        fetched = CLIENT.get(url, accept, MAX_REMOTE_IMAGE).await;
    }
    let Fetched::Ok {
        bytes,
        content_type,
        ..
    } = fetched
    else {
        return None;
    };
    let mime = sniff(&bytes).or_else(|| content_type.as_deref().and_then(safe_image_type))?;
    Some((bytes, mime))
}

async fn avatar<R: Runtime>(app: AppHandle<R>, path: String) -> Reply {
    let state = app.state::<AppState>();
    let email = percent_encoding::percent_decode_str(path.trim_start_matches('/'))
        .decode_utf8_lossy()
        .into_owned();
    let Ok(store) = state.store() else {
        return status(StatusCode::SERVICE_UNAVAILABLE);
    };
    let found = match email.strip_prefix("contact:") {
        Some(id) => {
            let Ok(id) = id.parse::<i64>() else {
                return status(StatusCode::BAD_REQUEST);
            };
            store
                .read(move |c| flymail_store::contacts::photo(c, id))
                .await
        }
        None => state.avatars.get(store, &email).await,
    };
    match found {
        Ok(Some(webp)) => image(webp, "image/webp"),
        Ok(None) => status(StatusCode::NOT_FOUND),
        Err(e) => {
            tracing::warn!(error = %e, "avatar lookup failed");
            status(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn inline_image<R: Runtime>(app: AppHandle<R>, path: String) -> Reply {
    let state = app.state::<AppState>();
    let Some((message, cid)) = split_path(&path) else {
        return status(StatusCode::BAD_REQUEST);
    };
    let cid = percent_encoding::percent_decode_str(&cid)
        .decode_utf8_lossy()
        .into_owned();
    let Ok(store) = state.store() else {
        return status(StatusCode::SERVICE_UNAVAILABLE);
    };
    let found = store
        .clone()
        .read(move |c| repo::attachment_by_content_id(c, message, &cid))
        .await;
    let Ok(Some(att)) = found else {
        return status(StatusCode::NOT_FOUND);
    };
    serve_attachment(&state, &att).await
}

async fn attachment_image<R: Runtime>(app: AppHandle<R>, path: String) -> Reply {
    let state = app.state::<AppState>();
    let Ok(id) = path.trim_matches('/').parse::<i64>() else {
        return status(StatusCode::BAD_REQUEST);
    };
    let Ok(store) = state.store() else {
        return status(StatusCode::SERVICE_UNAVAILABLE);
    };
    let found = store
        .clone()
        .read(move |c| repo::get_attachment(c, id))
        .await;
    let Ok(Some(att)) = found else {
        return status(StatusCode::NOT_FOUND);
    };
    if att.kind != AttachmentKind::Image {
        return status(StatusCode::FORBIDDEN);
    }
    serve_attachment(&state, &att).await
}

async fn serve_attachment(state: &AppState, att: &repo::AttachmentRow) -> Reply {
    match attachment_bytes(state, att).await {
        Ok(bytes) => match sniff(&bytes).or_else(|| safe_image_type(&att.mime_type)) {
            Some(mime) => image(bytes.as_ref().clone(), mime),
            None => status(StatusCode::UNSUPPORTED_MEDIA_TYPE),
        },
        Err(_) => status(StatusCode::BAD_GATEWAY),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_raster_images_pass() {
        assert_eq!(safe_image_type("image/PNG; charset=x"), Some("image/png"));
        assert_eq!(safe_image_type("image/svg+xml"), None);
        assert_eq!(safe_image_type("text/html"), None);
        assert_eq!(sniff(b"\x89PNG\r\n"), Some("image/png"));
        assert_eq!(sniff(b"<svg xmlns"), None);
    }

    #[test]
    fn paths_are_parsed_strictly() {
        assert_eq!(split_path("/42/3"), Some((42, "3".into())));
        assert_eq!(split_path("/42/logo%40x"), Some((42, "logo%40x".into())));
        assert_eq!(split_path("/../etc"), None);
    }
}
