//! 手机远程的私钥和设备列表存在哪里（[`alula_remote::Storage`]）。
//!
//! - Windows：用 DPAPI 加密后写进状态文件旁边单独的文件（`%LOCALAPPDATA%`，不随账户漫游）。便携版在
//!   便携数据目录里，拿到别的电脑上解不开，由用户决定重置。
//! - macOS：钥匙串。
//! - 其他：状态文件旁边、权限为 `0600` 的文件，**内容没有加密**，和 SSH 的私钥一样只靠文件权限保护。
//!   没有用 Secret Service：很多桌面没有它，或者登录后还没解锁，那时手机就连不上了。
//!
//! 收到的图片不加密，放在缓存目录里，见 [`crate::media`]；互传的记录也不加密，只有本人能读，见 [`super::transfer`]。
//!
//! 存过但读不出来时返回错误，不当成没有：那样会悄悄换一把私钥，配过对的设备都连不上了。

#![allow(
    clippy::disallowed_methods,
    reason = "只读写本机的状态目录，不会是远端的路径"
)]

use std::io;
use std::path::{Path, PathBuf};

use alula_remote::{Storage, Zeroizing};

use crate::media::Library;

#[cfg(windows)]
#[path = "store/windows.rs"]
mod imp;
#[cfg(all(target_os = "macos", not(any(test, feature = "test-support"))))]
#[path = "store/macos.rs"]
mod imp;
#[cfg(any(
    all(unix, not(target_os = "macos")),
    all(target_os = "macos", any(test, feature = "test-support"))
))]
#[path = "store/unix.rs"]
mod imp;

/// 私钥的名字。
const KEY: &str = "phone-key-v2";
/// 设备列表的名字。
const DEVICES: &str = "phone-devices-v2";
const JOURNAL: &str = "phone-journal-v1";
const RECEIPTS: &str = "phone-receipts-v2";

/// 存在目录 `dir` 里；macOS 上存在钥匙串里，用不到它。
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
    images: Library,
}

/// 内容坏了或者解不开，要用户决定重置。
fn damaged(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

impl Store {
    /// 当前用户的；找不到用户目录时为 `None`。
    pub fn user() -> Option<Self> {
        let state = winc_config::state_path()?;
        Some(Self {
            images: Library::user()?,
            ..Self::at(state.parent()?.to_path_buf())
        })
    }

    /// 存在目录 `dir` 里。
    pub fn at(dir: PathBuf) -> Self {
        Self {
            images: Library::at(dir.clone()),
            dir,
        }
    }

    /// 互传的记录放在哪个目录里。
    pub(super) fn transfers(&self) -> PathBuf {
        self.dir.join("transfers-v2")
    }

    /// 删掉私钥和设备列表：下次启动时另生成私钥，配过对的设备都要重新配对。
    ///
    /// # Errors
    ///
    /// 删不掉时返回错误。
    pub fn reset(&self) -> io::Result<()> {
        // 先删设备列表：中途失败时不会留下「有设备、没有私钥」。
        imp::remove(&self.dir, DEVICES)?;
        imp::remove(&self.dir, JOURNAL)?;
        imp::remove(&self.dir, RECEIPTS)?;
        imp::remove(&self.dir, KEY)
    }
}

impl Storage for Store {
    fn load_key(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        let key = imp::load(&self.dir, KEY)?;
        if key.is_none() && imp::load(&self.dir, DEVICES)?.is_some() {
            return Err(damaged("the key is missing but devices are paired"));
        }
        Ok(key)
    }

    fn save_key(&self, key: &[u8]) -> io::Result<()> {
        imp::save(&self.dir, KEY, key)
    }

    fn load_journal(&self) -> Option<String> {
        let bytes = imp::load(&self.dir, JOURNAL).ok()??;
        String::from_utf8(bytes.to_vec()).ok()
    }

    fn save_journal(&self, journal: &str) {
        let _ = imp::save(&self.dir, JOURNAL, journal.as_bytes());
    }

    fn load_receipts(&self) -> io::Result<Option<String>> {
        imp::load(&self.dir, RECEIPTS)?
            .map(|bytes| String::from_utf8(bytes.to_vec()).map_err(|_| damaged("invalid receipts")))
            .transpose()
    }

    fn save_receipts(&self, receipts: &str) -> io::Result<()> {
        imp::save(&self.dir, RECEIPTS, receipts.as_bytes())
    }

    fn load_devices(&self) -> io::Result<Option<String>> {
        let Some(devices) = imp::load(&self.dir, DEVICES)? else {
            return Ok(None);
        };
        let text = std::str::from_utf8(&devices).map_err(|_| damaged("not text"))?;
        Ok(Some(text.to_owned()))
    }

    fn save_devices(&self, devices: &str) -> io::Result<()> {
        imp::save(&self.dir, DEVICES, devices.as_bytes())
    }

    fn save_image(&self, jpeg: &[u8]) -> io::Result<PathBuf> {
        match self.images.add(jpeg) {
            Ok((_, path)) => Ok(path),
            Err(_) => Err(io::Error::other("could not store the image")),
        }
    }

    /// 不删：同样的内容只有一份，别的提问可能也在用。没人用的到期一起清理。
    fn drop_image(&self, _: &Path) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(dir: &std::path::Path) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = (std::fs::read_dir(dir).unwrap())
            .map(|entry| entry.unwrap().path())
            .collect();
        files.sort();
        files
    }

    #[test]
    fn legacy_pairings_and_receipts_are_not_reused() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path().to_path_buf());
        for name in ["phone-key", "phone-devices", "phone-receipts"] {
            imp::save(dir.path(), name, b"old").unwrap();
        }
        assert_eq!(store.load_key().unwrap(), None);
        assert_eq!(store.load_devices().unwrap(), None);
        assert_eq!(store.load_receipts().unwrap(), None);
        assert_ne!(store.transfers(), dir.path().join("transfers"));
    }

    #[test]
    fn the_key_and_devices_come_back_and_can_be_replaced() {
        let dir = tempfile::tempdir().unwrap();
        // 目录还不存在也行。
        let store = Store::at(dir.path().join("state"));
        assert_eq!(store.load_key().unwrap(), None);
        assert_eq!(store.load_devices().unwrap(), None);
        store.save_key(b"secret key").unwrap();
        for devices in ["{\"devices\":[]}", "{\"devices\":[\"客厅的平板\"]}"] {
            store.save_devices(devices).unwrap();
            assert_eq!(store.load_devices().unwrap().as_deref(), Some(devices));
        }
        let key = store.load_key().unwrap().unwrap();
        assert_eq!(&key[..], b"secret key");
        // 没有留下临时文件。
        assert_eq!(files(&store.dir).len(), 2);
        assert_eq!(store.load_receipts().unwrap(), None);
        store.save_receipts("first").unwrap();
        store.save_receipts("second").unwrap();
        assert_eq!(store.load_receipts().unwrap().as_deref(), Some("second"));

        store.save_journal("checkpoint");
        assert_eq!(store.load_journal().as_deref(), Some("checkpoint"));
        store.reset().unwrap();
        assert!(store.load_journal().is_none());
        assert!(files(&store.dir).is_empty());
        assert_eq!(store.load_key().unwrap(), None);
        store.reset().unwrap();
    }

    #[test]
    fn a_missing_key_with_paired_devices_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path().to_path_buf());
        store.save_devices("{}").unwrap();
        let error = store.load_key().unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[cfg(windows)]
    #[test]
    fn windows_files_are_encrypted_and_damage_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path().to_path_buf());
        store.save_key(b"secret key").unwrap();
        store.save_devices("the living room tablet").unwrap();
        let [devices, key] = files(dir.path()).try_into().unwrap();
        for (file, plain) in [(&key, "secret key"), (&devices, "living room")] {
            let stored = std::fs::read(file).unwrap();
            assert!(!stored.windows(plain.len()).any(|w| w == plain.as_bytes()));
        }

        // 改了一个字节、截断、清空、换成另一个文件的内容，都是错误，不是「没有」。
        let good = std::fs::read(&key).unwrap();
        let mut flipped = good.clone();
        *flipped.last_mut().unwrap() ^= 1;
        let other = std::fs::read(&devices).unwrap();
        for bad in [flipped, good[..good.len() / 2].to_vec(), Vec::new(), other] {
            std::fs::write(&key, bad).unwrap();
            let error = store.load_key().unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        }
        std::fs::write(&key, good).unwrap();
        assert!(store.load_key().unwrap().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn unix_files_are_only_for_the_owner() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path().to_path_buf());
        store.save_key(b"secret key").unwrap();
        store.save_key(b"another key").unwrap();
        for file in files(dir.path()) {
            let mode = std::fs::metadata(file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }
}
