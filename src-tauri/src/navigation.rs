//! Where the `WebView` may go (docs/SECURITY.md §4): the app's own pages and the message
//! frames, nothing else.
//!
//! Links inside a message arrive here because `WebKit` runs no event listener in a frame
//! without scripts, not even the parent's: the frontend can only give them a new window as
//! target, and that request is turned into the system browser or a new message.

use serde::Serialize;
use std::sync::atomic::Ordering;
use tauri::plugin::{Builder, TauriPlugin};

use tauri::{AppHandle, Emitter, Manager, Url, Wry};
use tauri_plugin_opener::OpenerExt;

use crate::state::AppState;

#[derive(Debug, PartialEq, Eq)]
enum Destination {
    Inside,
    Browser,
    Compose,
    Nowhere,
}

fn destination(url: &Url, dev: Option<&Url>) -> Destination {
    match url.scheme() {
        "tauri" => Destination::Inside,
        "about" if matches!(url.path(), "blank" | "srcdoc") => Destination::Inside,
        // How WebView2 serves the app's own pages.
        "http" | "https" if url.host_str() == Some("tauri.localhost") => Destination::Inside,
        "http" | "https" if dev.is_some_and(|d| d.origin() == url.origin()) => Destination::Inside,
        "http" | "https" => Destination::Browser,
        "mailto" => Destination::Compose,
        _ => Destination::Nowhere,
    }
}

/// Tells the page something it must not miss. It may still be loading, when a link or a
/// notification started the app: then it waits for `frontend_ready`.
pub fn tell(app: &AppHandle, event: &'static str, payload: &impl Serialize) {
    let state = app.state::<AppState>();
    if state.frontend_ready.load(Ordering::Acquire) {
        let _ = app.emit(event, payload);
    } else if let (Ok(mut waiting), Ok(payload)) =
        (state.waiting.lock(), serde_json::to_value(payload))
    {
        waiting.push((event, payload));
    }
}

/// Opens a new message as a `mailto:` link says.
pub fn compose(app: &AppHandle, url: &str) {
    tell(app, "compose-mailto", &url);
}

pub fn plugin() -> TauriPlugin<Wry> {
    Builder::new("flymail-navigation")
        .on_navigation(|webview, url| {
            let app = webview.app_handle();
            // Only `tauri dev` serves the pages from a local server.
            let dev = tauri::is_dev()
                .then(|| app.config().build.dev_url.clone())
                .flatten();
            match destination(url, dev.as_ref()) {
                Destination::Inside => return true,
                Destination::Browser => {
                    // The address stays out of the logs: it may identify the user.
                    if app.opener().open_url(url.as_str(), None::<&str>).is_err() {
                        tracing::warn!("could not open a link in the browser");
                    }
                }
                Destination::Compose => {
                    compose(app, url.as_str());
                }
                Destination::Nowhere => {
                    tracing::warn!(scheme = url.scheme(), "navigation refused");
                }
            }
            false
        })
        .build()
}

#[cfg(test)]
mod tests {
    use super::{Destination, destination};
    use tauri::Url;

    #[test]
    fn only_the_app_stays_in_the_webview() {
        let dev = Url::parse("http://localhost:1420").unwrap();
        let go = |url: &str, dev: Option<&Url>| destination(&Url::parse(url).unwrap(), dev);
        for own in [
            "tauri://localhost/",
            "http://tauri.localhost/index.html",
            "about:srcdoc",
            "about:blank",
        ] {
            assert_eq!(go(own, None), Destination::Inside, "{own}");
        }
        assert_eq!(
            go("http://localhost:1420/", Some(&dev)),
            Destination::Inside
        );
        // A link to a local server is a link like any other in the released app.
        assert_eq!(go("http://localhost:1420/", None), Destination::Browser);
        assert_eq!(
            go("http://localhost:8080/", Some(&dev)),
            Destination::Browser
        );
        assert_eq!(go("https://example.org/a?b=1", None), Destination::Browser);
        assert_eq!(
            go("https://tauri.localhost.example.org/", None),
            Destination::Browser
        );
        assert_eq!(go("mailto:anna@example.it", None), Destination::Compose);
        for refused in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,x",
        ] {
            assert_eq!(go(refused, None), Destination::Nowhere, "{refused}");
        }
    }
}
