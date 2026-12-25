//! 状态目录：同时只能有一个核心在用。
//!
//! 会话记录、设备列表和批准记录都在里面，两个程序各存一份内存里的就会互相覆盖。后台服务独占
//! （[`Claim::alone`]）；桌面版本来就能开几个进程，它们之间照旧，一起占着（[`Claim::shared`]）。
//! 锁由系统管，进程怎么退出都会放开。

#![allow(
    clippy::disallowed_methods,
    reason = "只访问本机的状态目录，不会是远端的路径"
)]

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// 锁文件的名字。
const FILE: &str = "agent.lock";

/// 占着状态目录，丢弃时放开。
#[derive(Debug)]
pub struct Claim {
    _file: File,
}

impl Claim {
    /// 独占目录 `dir`；别的程序在用时为 `None`。
    ///
    /// # Errors
    ///
    /// 锁文件打不开，或者文件系统不支持时返回错误。
    pub fn alone(dir: &Path) -> io::Result<Option<Self>> {
        Self::take(dir, File::try_lock)
    }

    /// 和其他桌面版一起占着目录 `dir`；后台服务在用时为 `None`。
    ///
    /// # Errors
    ///
    /// 同 [`Claim::alone`]。
    pub fn shared(dir: &Path) -> io::Result<Option<Self>> {
        Self::take(dir, File::try_lock_shared)
    }

    fn take(
        dir: &Path,
        lock: impl FnOnce(&File) -> Result<(), TryLockError>,
    ) -> io::Result<Option<Self>> {
        std::fs::create_dir_all(dir)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(FILE))?;
        match lock(&file) {
            Ok(()) => Ok(Some(Self { _file: file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}

/// 见 [`use_user_data`]。
static USER: AtomicBool = AtomicBool::new(false);

/// 用环境指定的状态目录，启动真的程序时调用。
///
/// 平时本来就是这样。打开 `test-support` 时核心默认不碰用户的文件，而一起编译的测试会让程序也带上
/// 它：用真进程的测试靠环境变量换掉目录，再由程序在这里说明自己不是单元测试。
pub fn use_user_data() {
    USER.store(true, Ordering::Relaxed);
}

/// 不碰用户的文件，只听回环地址。
pub(crate) fn testing() -> bool {
    cfg!(any(test, feature = "test-support")) && !USER.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// 刚放开的锁，等到能拿到为止，太久就失败。
    ///
    /// Unix 上锁跟着打开的文件走。别的测试同时在启动子进程时，子进程在 `exec` 之前也拿着这个文件，
    /// 这里放开后锁还会留一小会儿。
    fn released(take: impl Fn() -> io::Result<Option<Claim>>) -> Claim {
        let start = Instant::now();
        loop {
            if let Some(claim) = take().unwrap() {
                return claim;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "都退出了");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn the_service_and_the_desktop_never_share_the_records() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().join("state");
        let one = Claim::shared(&dir).unwrap().expect("没人在用");
        let two = Claim::shared(&dir).unwrap().expect("桌面版可以有几个");
        drop(one);
        assert!(Claim::alone(&dir).unwrap().is_none());
        drop(two);
        let service = released(|| Claim::alone(&dir));
        assert!(Claim::alone(&dir).unwrap().is_none());
        assert!(Claim::shared(&dir).unwrap().is_none());
        drop(service);
        released(|| Claim::shared(&dir));
    }
}
