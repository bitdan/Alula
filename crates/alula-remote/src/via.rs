//! 连接经过哪里：局域网还是 Tailscale。只用来显示，能不能连见 [`crate::server::allowed`]。

use std::net::{IpAddr, SocketAddr};

use crate::server::allowed;

/// 地址属于哪种网络。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    /// 局域网。
    Lan,
    /// Tailscale。
    Tailscale,
}

impl Via {
    /// `ip` 属于哪种；回环和公网地址返回 `None`。
    pub fn of(ip: IpAddr) -> Option<Self> {
        let ip = ip.to_canonical();
        let tailscale = match ip {
            IpAddr::V4(ip) => matches!(ip.octets(), [100, 64..=127, ..]),
            IpAddr::V6(ip) => matches!(ip.segments(), [0xfd7a, 0x115c, 0xa1e0, ..]),
        };
        match tailscale {
            true => Some(Via::Tailscale),
            false => (allowed(ip) && !ip.is_loopback()).then_some(Via::Lan),
        }
    }

    /// 设备经过哪里连着：`said` 是它自己说的地址，看不懂时按来源地址 `from` 判断。
    pub(crate) fn guess(said: Option<&str>, from: IpAddr) -> Option<Self> {
        let said = said.and_then(|said| said.parse::<SocketAddr>().ok());
        (said.and_then(|said| Self::of(said.ip()))).or_else(|| Self::of(from))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_device_is_asked_first_because_a_proxy_hides_where_it_came_from() {
        let guess = |said, from: &str| Via::guess(said, from.parse().unwrap());
        let (lan, tailscale) = (Some(Via::Lan), Some(Via::Tailscale));
        assert_eq!(guess(Some("100.101.2.3:27866"), "127.0.0.1"), tailscale);
        assert_eq!(guess(Some("[fd7a:115c:a1e0::1]:1"), "127.0.0.1"), tailscale);
        assert_eq!(guess(Some("192.168.1.20:27866"), "192.168.1.7"), lan);
        // 没说或看不懂：看来源。
        for said in [
            None,
            Some(""),
            Some("100.101.2.3"),
            Some("<b>x:1"),
            Some("8.8.8.8:1"),
        ] {
            assert_eq!(guess(said, "::ffff:100.64.0.9"), tailscale, "{said:?}");
            assert_eq!(guess(said, "fd00::7"), lan, "{said:?}");
            assert_eq!(guess(said, "127.0.0.1"), None, "{said:?}");
        }
    }
}
