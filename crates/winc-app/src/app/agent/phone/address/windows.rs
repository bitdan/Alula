//! 用 IP Helper 列出网卡。

#![allow(unsafe_code, reason = "IP Helper 只有 C 接口")]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
    GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows_sys::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6, SOCKET_ADDRESS,
};

use super::Adapter;

pub(super) fn computer_name() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

pub(super) fn adapters() -> Vec<Adapter> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS
        | GAA_FLAG_SKIP_ANYCAST
        | GAA_FLAG_SKIP_MULTICAST
        | GAA_FLAG_SKIP_DNS_SERVER;
    // 文档建议先给 15 KB；用 `u64` 保证对齐。
    let mut buffer = vec![0u64; 2 * 1024];
    let mut result = ERROR_BUFFER_OVERFLOW;
    for _ in 0..4 {
        let mut size = u32::try_from(buffer.len() * 8).unwrap_or(u32::MAX);
        // SAFETY: `buffer` 有 `size` 字节可写，8 字节对齐；`size` 是有效的指针。
        result = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_UNSPEC),
                flags,
                std::ptr::null(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        // 两次调用之间网卡可能变多，放不下就再来。
        if result != ERROR_BUFFER_OVERFLOW {
            break;
        }
        buffer.resize(size as usize / 8 + 512, 0);
    }
    let mut found = Vec::new();
    if result != ERROR_SUCCESS {
        return found;
    }
    let mut next: *const IP_ADAPTER_ADDRESSES_LH = buffer.as_ptr().cast();
    // SAFETY: 调用成功时 `buffer` 里是一条以空指针结尾的链表，各指针都指向 `buffer` 里面，循环期间
    // `buffer` 不变。
    while let Some(adapter) = unsafe { next.as_ref() } {
        next = adapter.Next;
        let mut ips = Vec::new();
        let mut address = adapter.FirstUnicastAddress.cast_const();
        // SAFETY: 同上。
        while let Some(entry) = unsafe { address.as_ref() } {
            address = entry.Next.cast_const();
            ips.extend(ip(&entry.Address));
        }
        // SAFETY: 两个名字都指向以 NUL 结尾的宽字符串，或者为空。
        let (name, description) =
            unsafe { (text(adapter.FriendlyName), text(adapter.Description)) };
        found.push(Adapter {
            name: format!("{name} {description}"),
            up: adapter.OperStatus == IfOperStatusUp,
            gateway: !adapter.FirstGatewayAddress.is_null(),
            ips,
        });
    }
    found
}

/// # Safety
///
/// `text` 为空，或者指向以 NUL 结尾的宽字符串。
unsafe fn text(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: 由调用方保证以 NUL 结尾，读到它为止。
    let units: Vec<u16> = (0..)
        .map(|at| unsafe { *text.add(at) })
        .take_while(|&unit| unit != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

fn ip(address: &SOCKET_ADDRESS) -> Option<IpAddr> {
    if address.lpSockaddr.is_null() {
        return None;
    }
    // SAFETY: 系统给的地址按 `sa_family` 决定是哪种结构，两种都按 4 字节对齐；IPv4 地址的各字节按
    // 网络字节序存放。
    unsafe {
        match (*address.lpSockaddr).sa_family {
            AF_INET => {
                let v4 = &*address.lpSockaddr.cast::<SOCKADDR_IN>();
                Some(Ipv4Addr::from(v4.sin_addr.S_un.S_addr.to_ne_bytes()).into())
            }
            AF_INET6 => {
                let v6 = &*address.lpSockaddr.cast::<SOCKADDR_IN6>();
                Some(Ipv6Addr::from(v6.sin6_addr.u.Byte).into())
            }
            _ => None,
        }
    }
}
