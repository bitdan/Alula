//! Local development preview. The project page can only supply selection evidence.
//! All actions come from a separate, non-navigable toolbar.
use url::{Host, Url};

#[cfg(windows)]
mod desktop;
#[cfg(windows)]
pub use desktop::{Action, Browser, Event};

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
