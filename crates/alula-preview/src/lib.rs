//! Local development preview. The project page can only supply selection evidence.
//! All actions come from a separate, non-navigable toolbar.
use url::{Host, Url};

#[cfg(windows)]
mod desktop;
#[cfg(windows)]
pub use desktop::Browser;
mod notes;
mod site;
pub use notes::{Note, Picture, Snapshot, draft, snapshot};

/// Project-relative display path for a static preview navigation.
pub fn project_path(raw: &str) -> Option<std::path::PathBuf> {
    let url = local_url(raw)?;
    let path = percent_encoding::percent_decode_str(url.path().strip_prefix('/')?)
        .decode_utf8()
        .ok()?;
    Some(std::path::PathBuf::from(path.as_ref()))
}
pub use site::Site;

/// The only messages a page backend can deliver to the editor.
#[derive(Debug)]
pub enum Event {
    /// Selected evidence and optional normalized crop, scoped to the document.
    Selection(u64, String, Option<[f64; 4]>),
    /// A document began loading.
    Navigation(u64),
    /// Display URL, stripped of query and fragment.
    Loaded(u64, String),
    /// Base64 JPEG (empty on error).
    Capture(u64, String),
}

/// Interactive selection tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Select a DOM element.
    Element,
    /// Drag a rectangle.
    Region,
    /// Freehand ink.
    Pen,
    /// Pin a text note at a point.
    Label,
}

/// Only the web content is platform-specific. Coordinates are logical pixels.
pub trait Page {
    /// Set the content bounds; an empty rectangle hides the page.
    fn arrange(&mut self, area: [f32; 4]);
    /// Current navigation generation.
    fn epoch(&self) -> u64;
    /// Current loopback address.
    fn url(&self) -> Option<String>;
    /// Start a user-requested local navigation.
    fn navigate(&self, raw: &str) -> bool;
    /// Reload the page.
    fn reload(&self);
    /// Move through same-origin history.
    fn history(&self, forward: bool);
    /// Return keyboard focus to the editor window.
    fn focus_editor(&self);
    /// Arm or cancel the page selection overlay.
    fn pick(&self, mode: Option<Mode>, mark: u64);
    /// Keep only these numbered marks. Never pass user text into the project page.
    fn marks(&self, ids: &[u64], visible: bool);
    /// Request a viewport screenshot.
    fn capture(&self);
}

/// Accept only credential-free loopback HTTP(S) addresses.
pub fn local_url(raw: &str) -> Option<Url> {
    let url = Url::parse(raw.trim()).ok()?;
    let local = match url.host()? {
        Host::Domain(name) => name == "localhost",
        Host::Ipv4(ip) => ip.is_loopback(),
        Host::Ipv6(ip) => ip.is_loopback(),
    };
    (local
        && matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && raw.len() <= 4096)
        .then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restricts_navigation() {
        for url in [
            "http://localhost:5173/",
            "https://127.0.0.1:3000",
            "http://[::1]/",
        ] {
            assert!(local_url(url).is_some());
        }
        for url in [
            "https://localhost.example",
            "http://localhost@evil.test",
            "file:///etc",
            "http://user@localhost",
            "javascript:alert(1)",
            "http://192.168.0.1",
        ] {
            assert!(local_url(url).is_none());
        }
    }
}
