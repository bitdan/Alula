//! 配对（约定第 3 节）：一次性密码和配对链接。

use std::time::{Duration, Instant};

use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::device::{Access, encode_key};
use crate::limits::{PAIRING_ADDRESSES, PAIRING_TRIES, PAIRING_TTL, SECRET_LEN};
use crate::noise::PublicKey;

/// 配对链接，画成二维码或让用户复制。里面有一次性密码，所以 `Debug` 不显示内容。
#[derive(Clone)]
pub struct PairingLink(Zeroizing<String>);

impl PairingLink {
    /// 链接的文字。不要写进日志。
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for PairingLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PairingLink(..)")
    }
}

/// 等着被用掉的一次性密码。
pub(crate) struct Pairing {
    secret: Zeroizing<[u8; SECRET_LEN]>,
    /// 配上以后给的权限。
    pub(crate) access: Access,
    expires: Instant,
    wrong: u32,
}

impl Pairing {
    pub(crate) fn new(secret: [u8; SECRET_LEN], access: Access, now: Instant) -> Self {
        Self {
            secret: Zeroizing::new(secret),
            access,
            expires: now + PAIRING_TTL,
            wrong: 0,
        }
    }

    /// 还能用多久；过期或作废时返回 `None`。
    pub(crate) fn remaining(&self, now: Instant) -> Option<Duration> {
        let left = self.expires.checked_duration_since(now)?;
        (!left.is_zero() && self.wrong < PAIRING_TRIES).then_some(left)
    }

    /// `secret` 对不对，错了记一次。不管错在哪里都比较一遍，时间不说明是哪一种。
    pub(crate) fn check(&mut self, secret: Option<&[u8; SECRET_LEN]>, now: Instant) -> bool {
        let same = (self.secret.as_slice())
            .ct_eq(secret.unwrap_or(&[0; SECRET_LEN]))
            .into();
        let right = secret.is_some() && same;
        let usable = self.remaining(now).is_some();
        if !right {
            self.wrong = self.wrong.saturating_add(1);
        }
        right && usable
    }

    /// 配对链接。`addresses` 是「主机:端口」，按推荐顺序。
    pub(crate) fn link(&self, key: &PublicKey, addresses: &[String]) -> PairingLink {
        let mut link = Zeroizing::new(String::with_capacity(512));
        link.push_str("alula://pair?v=1&k=");
        link.push_str(&encode_key(key));
        link.push_str("&s=");
        link.push_str(&Zeroizing::new(encode_key(&*self.secret)));
        link.push_str("&a=");
        for (n, address) in addresses.iter().take(PAIRING_ADDRESSES).enumerate() {
            if n > 0 {
                link.push(',');
            }
            escape_into(&mut link, address);
        }
        PairingLink(link)
    }
}

/// 按 URL 规则转义。冒号在参数里不用转义，留着二维码更小。
fn escape_into(out: &mut String, text: &str) {
    use std::fmt::Write;
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b':' => {
                out.push(char::from(byte));
            }
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
}
