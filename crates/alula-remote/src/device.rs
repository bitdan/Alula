//! 配过对的设备，以及私钥和设备列表存在哪里。

use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};

use data_encoding::BASE64URL_NOPAD;
use winc_config::Json;
use zeroize::Zeroizing;

use crate::limits::{MAX_MUTED, NAME_CHARS, SEEN_INTERVAL};
use crate::noise::PublicKey;
use crate::via::Via;
use crate::write::Object;

/// 设备能做什么，后面的包含前面的。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Access {
    /// 看会话。
    Read,
    /// 再加上发消息、停止、答复卡片、切换到不是全自动的权限模式。
    #[default]
    Operate,
    /// 再加上切换到全自动。
    FullAuto,
}

impl Access {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            Access::Read => "read",
            Access::Operate => "operate",
            Access::FullAuto => "full_auto",
        }
    }

    /// 不认识的按最小的权限。
    fn parse(name: &str) -> Self {
        match name {
            "operate" => Access::Operate,
            "full_auto" => Access::FullAuto,
            _ => Access::Read,
        }
    }
}

/// 一台配过对的设备，给界面看的。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// 设备的编号：公钥的 base64url。
    pub id: String,
    /// 设备自己报的名字，已经去掉控制字符。
    pub name: String,
    /// `android`、`ios`，或者以后才有的。
    pub platform: String,
    /// 能做什么。
    pub access: Access,
    /// 配对的时间，Unix 毫秒。
    pub paired: u64,
    /// 现在连着。
    pub online: bool,
    /// 连着时经过哪里；没连着或分不出时为 `None`。
    pub via: Option<Via>,
    /// 最近一次在线，Unix 毫秒；没连着过，或以前的版本没记时为 `None`。
    pub seen: Option<u64>,
}

/// 私钥、设备列表和收到的图片存在哪里，由调用方实现。
///
/// 私钥和设备列表对调用方不透明，原样存取。会在界面线程和连接的线程上调用，除了图片，不会同时调用两个。
///
/// # Windows 上怎么存
///
/// 用 DPAPI：`CryptProtectData` 加密后写进 `%LOCALAPPDATA%` 下单独的文件，读的时候
/// `CryptUnprotectData`（`windows-sys` 的 `Win32_Security_Cryptography`）。
///
/// - 标志用 `CRYPTPROTECT_UI_FORBIDDEN`，不要用 `CRYPTPROTECT_LOCAL_MACHINE`：那样这台电脑上的
///   别的用户也能解开。
/// - 放 `%LOCALAPPDATA%`，不放会漫游的 `%APPDATA%`，也不写进普通配置文件，那个文件用户会复制、备份。
/// - **设备列表一起加密**：能往列表里加一行的程序，就等于配对了一台设备。
/// - 解开后系统分配的缓冲区要清零再 `LocalFree`；本 crate 自己拿到的一份会清零。
/// - 先写临时文件再改名，断电时不会留下半个文件。
/// - 解不开（换了用户、重装系统）时要返回错误，不要当成「没有」：返回 `None` 会生成新的私钥，
///   以前配过对的设备就都连不上了，应当由用户决定重置。
///
/// 凭据管理器（`CredWriteW`）也行，但一条最多 2560 字节，装不下设备列表。DPAPI 挡不住以同一个用户
/// 运行的程序，这类程序本来就能控制 Alula。macOS 用钥匙串，Linux 用权限为 `0600` 的文件。`winc-app` 的
/// `app/agent/phone/store.rs` 就是这样做的。
pub trait Storage: Send + Sync {
    /// 读出私钥；从来没存过时返回 `None`。
    ///
    /// # Errors
    ///
    /// 存过但读不出来时返回错误，服务不会启动。
    fn load_key(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>>;

    /// 存下私钥。
    ///
    /// # Errors
    ///
    /// 没存下时返回错误，服务不会启动。
    fn save_key(&self, key: &[u8]) -> io::Result<()>;

    /// 读出消息回执。
    ///
    /// # Errors
    /// 已保存但无法读取时拒绝启动，避免丢掉去重记录。
    fn load_receipts(&self) -> io::Result<Option<String>>;

    /// 原子替换消息回执。
    ///
    /// # Errors
    /// 未写入时返回错误。
    fn save_receipts(&self, receipts: &str) -> io::Result<()>;

    /// 可丢弃的恢复索引。读取失败时重新发送快照。
    fn load_journal(&self) -> Option<String> {
        None
    }

    /// 原子替换恢复索引。失败不影响在线同步。
    fn save_journal(&self, _journal: &str) {}

    /// 读出设备列表；从来没存过时返回 `None`。
    ///
    /// # Errors
    ///
    /// 存过但读不出来时返回错误，服务不会启动。
    fn load_devices(&self) -> io::Result<Option<String>>;

    /// 存下设备列表。
    ///
    /// # Errors
    ///
    /// 没存下时返回错误。
    fn save_devices(&self, devices: &str) -> io::Result<()>;

    /// 把随消息发来的一张图片存成文件，返回它在哪里。已经核对过是完整的 JPEG；文件名由调用方定，
    /// 旧的也由调用方清理。在连接的线程上调用，几台设备可能同时发。
    ///
    /// # Errors
    ///
    /// 没存下时返回错误，消息不会发出。
    fn save_image(&self, jpeg: &[u8]) -> io::Result<PathBuf>;

    /// 消息没有发出，[`Storage::save_image`] 存下的这张用不到了。
    fn drop_image(&self, image: &Path);
}

/// 配过对的设备，存下来的。
#[derive(Clone)]
pub(crate) struct Paired {
    pub(crate) key: PublicKey,
    pub(crate) name: String,
    pub(crate) platform: String,
    pub(crate) access: Access,
    pub(crate) paired: u64,
    /// 最近一次在线，Unix 毫秒。
    pub(crate) seen: Option<u64>,
    /// 静音的会话：有 `record` 的记它，没有的记这次启动里的编号。
    pub(crate) muted: VecDeque<String>,
}

impl Paired {
    /// 静音或取消，返回有没有变。
    pub(crate) fn mute(&mut self, session: &str, muted: bool) -> bool {
        match self.muted.iter().position(|s| s == session) {
            Some(at) if !muted => {
                self.muted.remove(at);
            }
            None if muted => {
                self.muted.push_back(session.to_owned());
                if self.muted.len() > MAX_MUTED {
                    self.muted.pop_front();
                }
            }
            _ => return false,
        }
        true
    }
}

pub(crate) fn encode_key(key: &[u8]) -> String {
    BASE64URL_NOPAD.encode(key)
}

/// 解出 `N` 字节的 base64url；格式或长度不对时返回 `None`。
pub(crate) fn decode<const N: usize>(text: &str) -> Option<[u8; N]> {
    BASE64URL_NOPAD
        .decode(text.as_bytes())
        .ok()?
        .try_into()
        .ok()
}

/// 设备自己报的名字：去掉控制字符和会打乱显示方向的字符，限制长度。
pub(crate) fn clean_name(name: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let name: String = name.chars().filter(|&c| !hidden(c)).collect();
    name.trim().chars().take(NAME_CHARS).collect()
}

/// 写成存下来的样子。
pub(crate) fn write_devices(devices: &[Paired]) -> String {
    let devices = devices.iter().map(|device| {
        Object::new()
            .text("key", &encode_key(&device.key))
            .text("name", &device.name)
            .text("platform", &device.platform)
            .text("access", device.access.name())
            .number("paired", device.paired)
            .maybe_number("seen", device.seen)
            .texts("muted", device.muted.iter().map(String::as_str))
            .done()
    });
    Object::new().list("devices", devices).done()
}

/// 读回 [`write_devices`] 写的；看不懂时返回错误，不当成没有设备。
pub(crate) fn read_devices(text: &str) -> io::Result<Vec<Paired>> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "device list is damaged");
    let json = Json::parse(text).ok_or_else(bad)?;
    let items = (json.get("devices").and_then(Json::as_array)).ok_or_else(bad)?;
    let device = |item: &Json| {
        let text = |key| Some(item.get(key)?.as_str()?.to_owned());
        Some(Paired {
            key: decode(&text("key")?)?,
            name: text("name")?,
            platform: text("platform")?,
            access: Access::parse(&text("access")?),
            paired: item.get("paired")?.as_number()? as u64,
            seen: (item.get("seen").and_then(Json::as_number)).map(|at| at as u64),
            muted: (item.get("muted")?.as_array()?.iter())
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect(),
        })
    };
    items
        .iter()
        .map(|item| device(item).ok_or_else(bad))
        .collect()
}

/// 设备又在线时该记下的时间。系统时钟被小幅往回调时不变小；差得多就是以前的时钟不对，按现在的。
pub(crate) fn later_seen(before: Option<u64>, now: u64) -> u64 {
    match before {
        Some(before) if before.abs_diff(now) < SEEN_INTERVAL.as_millis() as u64 => before.max(now),
        _ => now,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_step_back_of_the_clock_does_not_count() {
        let hour = 60 * 60 * 1000;
        assert_eq!(later_seen(None, hour), hour);
        assert_eq!(later_seen(Some(hour), hour + 5), hour + 5);
        assert_eq!(later_seen(Some(hour), hour - 5), hour);
        assert_eq!(later_seen(Some(24 * hour), hour), hour);
    }
}
