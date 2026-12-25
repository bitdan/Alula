//! 手机可能连得上的本机地址，写进配对二维码，按最可能连上的在前。
//!
//! App 会同时去连这些地址，谁先通就用谁，所以次序只影响显示，以及超过 8 个时留下哪几个。去掉明显
//! 连不上的：没接通的网卡，只在本机有用的虚拟网卡（Hyper-V、WSL、Docker、虚拟机、代理软件），没分到
//! 地址时自动取的 `169.254`、`fe80::`，和远程服务本来就不接受的公网地址。

use std::net::{IpAddr, SocketAddr};

use alula_remote::Via;
use winc_i18n::t;

#[cfg(windows)]
#[path = "address/windows.rs"]
mod imp;
#[cfg(unix)]
#[path = "address/unix.rs"]
mod imp;

pub(super) mod watch;

/// 配对链接里最多放这么多个地址（约定第 3 节）。
const MOST: usize = 8;

/// 一块网卡。
#[derive(Debug, Clone, Default)]
pub(super) struct Adapter {
    /// 系统里的名字和说明。
    pub name: String,
    /// 接通了。
    pub up: bool,
    /// 能从它出去：有默认网关。
    pub gateway: bool,
    /// 它的地址。
    pub ips: Vec<IpAddr>,
}

/// 为什么没有可用的地址。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoAddress {
    /// 没连上网络。
    Offline,
    /// 只有虚拟网卡的地址。
    OnlyVirtual,
    /// 只有公网地址。
    OnlyPublic,
}

impl NoAddress {
    /// 怎么回事，能怎么办。
    pub fn text(self) -> &'static str {
        match self {
            NoAddress::Offline => t!("agent-phone-no-network"),
            NoAddress::OnlyVirtual => t!("agent-phone-only-virtual"),
            NoAddress::OnlyPublic => t!("agent-phone-only-public"),
        }
    }
}

/// 这台电脑的一个地址。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalAddress {
    /// 「主机:端口」。
    pub text: String,
    /// 局域网还是 Tailscale。
    pub via: Via,
    /// 用户在设置里填写的，网卡上没有。
    pub manual: bool,
}

/// 名字里有这些的是虚拟网卡。
const VIRTUAL: [&str; 8] = [
    "vethernet",
    "hyper-v",
    "virtualbox",
    "vmware",
    "docker",
    "wsl",
    "npcap",
    "loopback",
];
/// 名字以这些开头的是虚拟网卡（Linux、macOS）。
const VIRTUAL_PREFIX: [&str; 7] = ["veth", "br-", "virbr", "vmnet", "bridge", "awdl", "llw"];

fn is_virtual(name: &str) -> bool {
    let name = name.to_lowercase();
    VIRTUAL.iter().any(|v| name.contains(v)) || VIRTUAL_PREFIX.iter().any(|v| name.starts_with(v))
}

/// 是代理软件（Clash、sing-box 等）建的网卡：名字随软件变，只能看地址。`198.18.0.0/15` 是留给测试的
/// 网段，`fdfe:dcba:9876::` 是它们默认的 IPv6 地址，正常的局域网都不会用。
fn is_proxy(adapter: &Adapter) -> bool {
    adapter.ips.iter().any(|ip| match ip {
        IpAddr::V4(ip) => matches!(ip.octets(), [198, 18 | 19, ..]),
        IpAddr::V6(ip) => matches!(ip.segments(), [0xfdfe, 0xdcba, 0x9876, ..]),
    })
}

/// 地址的种类，越靠前越可能连上；`None` 是不能用的。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    /// 接着路由器的局域网：手机多半在同一个网里。
    Lan,
    /// 在外面也能连，但手机上要装 Tailscale。
    Tailscale,
    /// 没有网关的局域网，例如网线直连。
    Isolated,
    LanV6,
    TailscaleV6,
}

fn rank(ip: IpAddr, gateway: bool) -> Option<Rank> {
    match ip {
        IpAddr::V4(v4) => match v4.octets() {
            [100, 64..=127, ..] => Some(Rank::Tailscale),
            _ if v4.is_private() && gateway => Some(Rank::Lan),
            _ if v4.is_private() => Some(Rank::Isolated),
            _ => None,
        },
        IpAddr::V6(v6) => match v6.segments() {
            [0xfd7a, 0x115c, 0xa1e0, ..] => Some(Rank::TailscaleV6),
            _ if v6.is_unique_local() => Some(Rank::LanV6),
            _ => None,
        },
    }
}

/// 自动取的、只在一块网卡上有效的地址，或者回环地址：说明不了连着什么网络。
fn is_local(ip: IpAddr) -> bool {
    ip.is_loopback()
        || match ip {
            IpAddr::V4(ip) => ip.is_link_local() || ip.is_unspecified(),
            IpAddr::V6(ip) => ip.is_unicast_link_local() || ip.is_unspecified(),
        }
}

/// 从 `adapters` 里选出手机可能连得上的，最可能的在前。
///
/// # Errors
///
/// 一个也没有时返回原因。
fn choose(adapters: &[Adapter]) -> Result<Vec<IpAddr>, NoAddress> {
    let (mut found, mut skipped, mut public) = (Vec::new(), false, false);
    for adapter in adapters.iter().filter(|a| a.up) {
        // Hyper-V 的外部交换机接管了真网卡的地址，它有网关，要留下。
        let hidden = !adapter.gateway && is_virtual(&adapter.name);
        let proxy = is_proxy(adapter);
        for &ip in adapter.ips.iter().filter(|ip| !is_local(**ip)) {
            match rank(ip, adapter.gateway) {
                _ if proxy => skipped = true,
                Some(_) if hidden => skipped = true,
                Some(rank) => found.push((rank, ip)),
                None => public = true,
            }
        }
    }
    found.sort_by_key(|(rank, _)| *rank);
    let mut ips: Vec<IpAddr> = Vec::new();
    for (_, ip) in found {
        if !ips.contains(&ip) {
            ips.push(ip);
        }
    }
    ips.truncate(MOST);
    match (ips.is_empty(), public, skipped) {
        (false, ..) => Ok(ips),
        (true, true, _) => Err(NoAddress::OnlyPublic),
        (true, false, true) => Err(NoAddress::OnlyVirtual),
        (true, false, false) => Err(NoAddress::Offline),
    }
}

/// 在 `adapters` 之外加上用户填写的 Tailscale 地址 `tailscale`：代理软件内置的 Tailscale 没有网卡。
fn with_tailscale(mut adapters: Vec<Adapter>, tailscale: Option<IpAddr>) -> Vec<Adapter> {
    adapters.extend(tailscale.map(|ip| Adapter {
        name: "Tailscale".to_owned(),
        up: true,
        gateway: false,
        ips: vec![ip],
    }));
    adapters
}

/// 手机可能连得上的地址，写成「主机:端口」；`tailscale` 是用户填写的 Tailscale 地址。
///
/// # Errors
///
/// 一个也没有时返回原因。
pub(crate) fn find(port: u16, tailscale: Option<IpAddr>) -> Result<Vec<LocalAddress>, NoAddress> {
    describe(imp::adapters(), port, tailscale)
}

fn describe(
    adapters: Vec<Adapter>,
    port: u16,
    tailscale: Option<IpAddr>,
) -> Result<Vec<LocalAddress>, NoAddress> {
    let written = tailscale.filter(|ip| !adapters.iter().any(|a| a.up && a.ips.contains(ip)));
    let ips = choose(&with_tailscale(adapters, tailscale))?;
    Ok((ips.into_iter())
        .map(|ip| LocalAddress {
            text: SocketAddr::new(ip, port).to_string(),
            via: Via::of(ip).unwrap_or(Via::Lan),
            manual: written == Some(ip),
        })
        .collect())
}

/// 这台电脑的名字，显示在 App 上。
pub(crate) fn computer_name() -> String {
    let name = imp::computer_name().unwrap_or_default();
    // macOS 的主机名带着 `.local`。
    let name = name.trim().trim_end_matches(".local");
    match name.is_empty() {
        true => winc_version::product::NAME.to_owned(),
        false => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(name: &str, gateway: bool, ips: &[&str]) -> Adapter {
        Adapter {
            name: name.to_owned(),
            up: true,
            gateway,
            ips: ips.iter().map(|ip| ip.parse().unwrap()).collect(),
        }
    }

    fn chosen(adapters: &[Adapter]) -> Vec<String> {
        let ips = choose(adapters).unwrap();
        ips.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn the_most_reachable_addresses_come_first() {
        let mut off = adapter("以太网 2", true, &["192.168.9.9"]);
        off.up = false;
        let adapters = [
            adapter("Tailscale", false, &["fd7a:115c:a1e0::1", "100.101.2.3"]),
            adapter("直连", false, &["10.0.0.5"]),
            adapter("vEthernet (WSL)", false, &["172.28.0.1"]),
            adapter("VMware Network Adapter VMnet8", false, &["192.168.80.1"]),
            adapter("docker0", false, &["172.17.0.1"]),
            adapter("br-1f2e3d", false, &["172.18.0.1"]),
            adapter(
                "WLAN",
                true,
                &["fe80::1", "fd00::5", "2001:db8::1", "192.168.1.20"],
            ),
            off,
        ];
        assert_eq!(
            chosen(&adapters),
            [
                "192.168.1.20",
                "100.101.2.3",
                "10.0.0.5",
                "fd00::5",
                "fd7a:115c:a1e0::1"
            ]
        );
    }

    #[test]
    fn a_virtual_switch_that_owns_the_real_network_is_kept() {
        let bridged = adapter("vEthernet (外部)", true, &["192.168.1.20", "192.168.1.20"]);
        assert_eq!(chosen(&[bridged]), ["192.168.1.20"]);
    }

    #[test]
    fn a_proxy_app_is_known_by_its_addresses() {
        let wlan = adapter("以太网", true, &["192.168.1.20"]);
        let mihomo = ["fdfe:dcba:9876::1", "198.18.0.1"];
        for (gateway, ips) in [
            (false, &mihomo[..]),
            (true, &mihomo[..]),
            (false, &["172.19.0.1", "fdfe:dcba:9876::1"][..]),
        ] {
            let proxy = adapter("FlClash FlClash Tunnel", gateway, ips);
            assert_eq!(chosen(&[proxy.clone(), wlan.clone()]), ["192.168.1.20"]);
            assert_eq!(choose(&[proxy]), Err(NoAddress::OnlyVirtual));
        }
    }

    #[test]
    fn no_address_says_why() {
        let none = |adapters: &[Adapter]| choose(adapters).unwrap_err();
        assert_eq!(none(&[]), NoAddress::Offline);
        let unplugged = adapter("WLAN", false, &["169.254.3.4", "fe80::2", "127.0.0.1"]);
        assert_eq!(none(&[unplugged]), NoAddress::Offline);
        let nat = adapter("vEthernet (WSL)", false, &["172.28.0.1"]);
        assert_eq!(none(&[nat]), NoAddress::OnlyVirtual);
        // 100.128 起已经不是 Tailscale 的。
        let public = adapter("eth0", true, &["203.0.113.7", "100.128.0.1"]);
        assert_eq!(none(&[public]), NoAddress::OnlyPublic);
    }

    #[test]
    fn a_tailscale_address_the_user_wrote_is_added_once() {
        let ip = Some("100.101.2.3".parse().unwrap());
        let wlan = adapter("WLAN", true, &["192.168.1.20"]);
        let both = ["192.168.1.20", "100.101.2.3"];
        assert_eq!(chosen(&with_tailscale(vec![wlan.clone()], ip)), both);
        let official = adapter("Tailscale", false, &["100.101.2.3"]);
        assert_eq!(chosen(&with_tailscale(vec![wlan, official], ip)), both);
        assert_eq!(chosen(&with_tailscale(Vec::new(), ip)), ["100.101.2.3"]);
    }

    #[test]
    fn an_address_says_where_it_leads_and_who_wrote_it() {
        let ip = Some("100.101.2.3".parse().unwrap());
        let of = |adapters: Vec<Adapter>| -> Vec<(String, Via, bool)> {
            let found = describe(adapters, 27866, ip).unwrap();
            found
                .into_iter()
                .map(|a| (a.text, a.via, a.manual))
                .collect()
        };
        let lan = || ("192.168.1.20:27866".to_owned(), Via::Lan, false);
        let tailscale = |manual| ("100.101.2.3:27866".to_owned(), Via::Tailscale, manual);
        let wlan = adapter("WLAN", true, &["192.168.1.20"]);
        assert_eq!(of(vec![wlan.clone()]), [lan(), tailscale(true)]);
        let official = adapter("Tailscale", false, &["100.101.2.3"]);
        assert_eq!(of(vec![wlan, official]), [lan(), tailscale(false)]);
    }

    #[test]
    fn at_most_eight_and_ipv6_is_bracketed() {
        let many: Vec<String> = (1..=12).map(|n| format!("192.168.1.{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(chosen(&[adapter("eth0", true, &many)]).len(), 8);
        let v6 = SocketAddr::new("fd00::5".parse().unwrap(), 27866);
        assert_eq!(v6.to_string(), "[fd00::5]:27866");
    }

    #[test]
    fn the_system_lists_its_adapters() {
        // 每台电脑都有回环网卡。
        let adapters = imp::adapters();
        assert!(
            adapters
                .iter()
                .any(|a| a.ips.iter().any(IpAddr::is_loopback))
        );
        assert!(!computer_name().is_empty());
    }
}
