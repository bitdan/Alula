//! 用 `getifaddrs` 列出网卡。

#![allow(unsafe_code, reason = "getifaddrs、gethostname 只有 C 接口")]
#![allow(
    clippy::disallowed_methods,
    reason = "读的是本机的路由表，不会是远端的路径"
)]

use std::ffi::CStr;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use super::Adapter;

pub(super) fn computer_name() -> Option<String> {
    let mut name = [0u8; 256];
    // SAFETY: `name` 有这么多字节可写；少给一个字节，保证以 NUL 结尾。
    let done = unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len() - 1) };
    let name = CStr::from_bytes_until_nul(&name).ok()?;
    (done == 0).then(|| name.to_string_lossy().into_owned())
}

/// 有默认网关的网卡。macOS 上没有简单的办法查，把有线和无线网卡（`en0`……）都算作有。
fn has_gateway(name: &str) -> bool {
    if cfg!(target_os = "macos") {
        return name.starts_with("en");
    }
    // 各列：网卡、目的地址、网关……；目的地址全 0 的是默认路由。
    let routes = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
    (routes.lines().skip(1)).any(|line| {
        let mut columns = line.split_whitespace();
        columns.next() == Some(name) && columns.next() == Some("00000000")
    })
}

pub(super) fn adapters() -> Vec<Adapter> {
    let mut found: Vec<Adapter> = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: `list` 是有效的输出指针。
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return found;
    }
    let mut next = list.cast_const();
    // SAFETY: 调用成功时 `list` 是一条以空指针结尾的链表，释放以前一直有效。
    while let Some(entry) = unsafe { next.as_ref() } {
        next = entry.ifa_next.cast_const();
        // SAFETY: `ifa_name` 指向以 NUL 结尾的名字。
        let name = unsafe { CStr::from_ptr(entry.ifa_name) }.to_string_lossy();
        let at = match found.iter().position(|a| a.name == *name) {
            Some(at) => at,
            None => {
                let running = libc::IFF_UP as u32 | libc::IFF_RUNNING as u32;
                found.push(Adapter {
                    up: entry.ifa_flags as u32 & running == running,
                    gateway: has_gateway(&name),
                    name: name.into_owned(),
                    ips: Vec::new(),
                });
                found.len() - 1
            }
        };
        found[at].ips.extend(ip(entry.ifa_addr));
    }
    // SAFETY: `list` 由 `getifaddrs` 分配，此后不再使用。
    unsafe { libc::freeifaddrs(list) };
    found
}

fn ip(address: *const libc::sockaddr) -> Option<IpAddr> {
    // SAFETY: 为空，或者按 `sa_family` 决定是哪种结构；不保证对齐，所以按未对齐读。
    unsafe {
        match i32::from(address.as_ref()?.sa_family) {
            libc::AF_INET => {
                let v4 = address.cast::<libc::sockaddr_in>().read_unaligned();
                Some(Ipv4Addr::from(v4.sin_addr.s_addr.to_ne_bytes()).into())
            }
            libc::AF_INET6 => {
                let v6 = address.cast::<libc::sockaddr_in6>().read_unaligned();
                Some(Ipv6Addr::from(v6.sin6_addr.s6_addr).into())
            }
            _ => None,
        }
    }
}
