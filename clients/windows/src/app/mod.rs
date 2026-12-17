//! The app (Freefall.exe): everything that decides something, OS-neutral and
//! tested on any OS. The window, WebView2, tray and processes are in `gui`
//! (Windows only).

pub mod brain;
pub mod bridge;
pub mod instance;
pub mod open;
pub mod settings;
pub mod steps;
pub mod vad;
/// WAV files for the on-screen tests and the unit tests; not in release builds.
#[cfg(any(test, debug_assertions))]
pub mod wav;

/// The page's files, embedded by build.rs.
pub mod ui {
    include!(concat!(env!("OUT_DIR"), "/ui_files.rs"));

    /// A file of the page and its content type.
    pub fn file(name: &str) -> Option<(&'static [u8], &'static str)> {
        let bytes = UI_FILES.iter().find(|(n, _)| *n == name)?.1;
        Some((bytes, content_type(name)))
    }

    pub fn content_type(name: &str) -> &'static str {
        match name.rsplit('.').next().unwrap_or_default() {
            "html" => "text/html; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            "js" => "text/javascript; charset=utf-8",
            "svg" => "image/svg+xml",
            "png" => "image/png",
            "json" => "application/json",
            _ => "application/octet-stream",
        }
    }

    /// The origin the page is served from: a reserved name (.invalid) that no
    /// network request can reach; WebView2 hands every request to the host.
    pub const ORIGIN: &str = "https://app.freefall.invalid";

    /// The file a request URL names, or None outside our origin.
    pub fn path_of(url: &str) -> Option<&str> {
        let rest = url.strip_prefix(ORIGIN)?.strip_prefix('/')?;
        let path = rest.split(['?', '#']).next().unwrap_or_default();
        Some(if path.is_empty() { "index.html" } else { path })
    }

    /// Served with every file: our own scripts, styles and images only; no
    /// network, no frames, no forms sent anywhere.
    pub const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; \
                           font-src 'self'; connect-src 'none'; frame-src 'none'; frame-ancestors 'none'; \
                           form-action 'none'; base-uri 'none'; object-src 'none'";

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_page_is_embedded_and_served_from_our_origin_only() {
            assert!(
                file("index.html").is_some_and(|(b, t)| b.starts_with(b"<!doctype html") && t.starts_with("text/html"))
            );
            assert!(file("app.js").is_some());
            assert!(file("CONTRACT.md").is_none(), "notes are not served");
            assert_eq!(path_of("https://app.freefall.invalid/"), Some("index.html"));
            assert_eq!(path_of("https://app.freefall.invalid/app.js?v=1"), Some("app.js"));
            assert_eq!(
                path_of("https://app.freefall.invalid/overlay.html#x"),
                Some("overlay.html")
            );
            assert_eq!(path_of("https://app.freefall.invalid.evil.com/app.js"), None);
            assert_eq!(path_of("https://example.com/"), None);
            assert_eq!(content_type("styles.css"), "text/css; charset=utf-8");
            assert!(CSP.starts_with("default-src 'none'") && !CSP.contains("unsafe"));
        }
    }
}
