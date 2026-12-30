//! 收一个文件：接着写没收完的那个，收完核对，再换成正式的名字。

use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::Duration;

use alula_remote::{Code, Failure, Goods, Incoming, Item, Leg, Lost};
use sha2::{Digest, Sha256};

use super::folder::{self, NO_FOLLOW};
use super::name::numbered;
use super::{RESERVE, Transfers, keep, lock, write_lost};

/// 重名时最多试到第几个。
const NAMES: usize = 10_000;

/// 打开着的没收完的文件。
pub(super) struct Part {
    file: File,
    hash: Sha256,
    have: u64,
}

/// 一个文件同一时刻只有一处在写：断线重连时，旧的连接可能还没发现自己断了。
#[derive(Default)]
pub(super) struct Slot(Mutex<Option<Part>>);

impl Slot {
    pub(super) fn lock(&self) -> MutexGuard<'_, Option<Part>> {
        lock(&self.0)
    }

    /// 正在写。
    pub(super) fn is_busy(&self) -> bool {
        matches!(self.0.try_lock(), Err(TryLockError::WouldBlock))
    }
}

/// 要收的文件放在哪里。
pub(super) struct Landing {
    pub(super) folder: PathBuf,
    pub(super) part: String,
}

/// 正在收的一个文件。
struct Receiving {
    transfers: Transfers,
    device: String,
    id: String,
    hold: u64,
    slot: Arc<Slot>,
    have: u64,
    /// 开始时的样子。
    first: Item,
}

/// 同 `File::options`，不跟随链接。
pub(super) fn plain_options() -> OpenOptions {
    let mut options = File::options();
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, NO_FOLLOW);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, NO_FOLLOW);
    options
}

impl Transfers {
    /// 给一个 `size` 字节的文件找地方：看文件夹能不能用、放不放得下，建好没收完时用的文件。
    pub(super) fn make_room(&self, size: u64) -> Result<Landing, Lost> {
        if size > self.0.world.most {
            return Err(Lost::TooLarge);
        }
        let folder = self.find_folder(true).map_err(|_| Lost::NoFolder)?;
        let folder = winc_config::files::canonicalize(folder).map_err(|_| Lost::NoFolder)?;
        let dir = folder::pending(&folder).map_err(|_| Lost::NoFolder)?;
        // 别的没收完的也要用。
        let promised: u64 = (self.book().shelves.values().flatten())
            .filter(|r| r.incoming && !r.leg.is_over())
            .map(|r| r.size() - r.have.min(r.size()))
            .sum();
        // 查不到剩多少时先收着，写不下时再说。
        let free = (self.0.world.free)(&folder).unwrap_or(u64::MAX);
        if free < size.saturating_add(promised).saturating_add(RESERVE) {
            return Err(Lost::NoSpace);
        }
        let part = super::new_id().map_err(|_| Lost::Other)? + ".part";
        let made = plain_options()
            .write(true)
            .create_new(true)
            .open(dir.join(&part));
        match made {
            Ok(_) => Ok(Landing { folder, part }),
            Err(e) if write_lost(&e) == Lost::NoSpace => Err(Lost::NoSpace),
            Err(_) => Err(Lost::NoFolder),
        }
    }

    pub(super) fn receive(
        &self,
        device: &str,
        id: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<Box<dyn Incoming>, Failure> {
        let (mut receiving, at, size) = {
            let mut book = self.book();
            let record = (book.find(device, id)).ok_or_else(super::courier::unknown)?;
            if !record.incoming || !matches!(record.goods, Goods::File { .. }) {
                let what = "not a file from this device";
                return Err(Failure::new(Code::NotPossible, what));
            }
            let landing = (record.folder.clone())
                .filter(|_| !record.leg.is_over() && !record.landing)
                .map(|folder| (folder, record.part.clone()));
            let Some(landing) = landing else {
                return Err(super::courier::over());
            };
            let size = record.size();
            book.hold += 1;
            let hold = book.hold;
            let record = book.change(device, id, |r| {
                r.hold = hold;
                r.leg = Leg::Moving;
            });
            let first = (record.ok_or_else(super::courier::unknown)?).item(keep());
            let key = (device.to_owned(), id.to_owned());
            let receiving = Receiving {
                transfers: self.clone(),
                device: device.to_owned(),
                id: id.to_owned(),
                hold,
                slot: Arc::clone(book.slots.entry(key).or_default()),
                have: 0,
                first,
            };
            (receiving, landing, size)
        };
        self.nudge();
        // 旧的连接正在写的话等它写完这一段，它随后会发现自己不算数了。
        let slot = Arc::clone(&receiving.slot);
        let mut part = slot.lock();
        if part.is_none() {
            match open(&at.0, &at.1, size, stop) {
                Ok(opened) => *part = Some(opened),
                // 要断开了，下次再来。
                Err(None) => return Err(Failure::new(Code::Failed, "stopping")),
                Err(Some(lost)) => {
                    receiving.fail(&mut part, lost);
                    return Err(Failure::new(Code::Failed, "could not open the file"));
                }
            }
        }
        receiving.have = part.as_ref().map_or(0, |part| part.have);
        drop(part);
        self.progress(device, id, receiving.have);
        Ok(Box::new(receiving))
    }
}

/// 打开没收完的文件，把已经有的重读一遍。`stop` 说要停时返回 `None`。
fn open(
    folder: &Path,
    name: &str,
    size: u64,
    stop: &dyn Fn() -> bool,
) -> Result<Part, Option<Lost>> {
    let dir = folder::pending(folder).map_err(|_| Some(Lost::NoFolder))?;
    let file = plain_options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(name))
        .map_err(|e| Some(write_lost(&e)))?;
    let part = reread(file, size, stop).map_err(|e| Some(write_lost(&e)))?;
    part.ok_or(None)
}

/// 读到末尾，正好是接着写的地方。
fn reread(mut file: File, size: u64, stop: &dyn Fn() -> bool) -> io::Result<Option<Part>> {
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::other("not a plain file"));
    }
    // 比说好的还长：不是这里写的，从头来。
    if meta.len() > size {
        file.set_len(0)?;
    }
    let (mut hash, mut have) = (Sha256::new(), 0);
    let mut buffer = vec![0; 1024 * 1024];
    while !stop() {
        match file.read(&mut buffer)? {
            0 => return Ok(Some(Part { file, hash, have })),
            len => {
                hash.update(&buffer[..len]);
                have += len as u64;
            }
        }
    }
    Ok(None)
}

impl Receiving {
    fn check(&self) -> Option<Item> {
        self.transfers
            .check(&self.device, &self.id, self.hold, &self.first)
    }

    /// 没收成：删掉收了一半的。
    fn fail(&self, part: &mut Option<Part>, lost: Lost) -> Item {
        *part = None;
        let leftover = {
            let mut book = self.transfers.book();
            super::take_leftover(&mut book, &self.device, &self.id)
        };
        // `slot` 正占着，不能再去占。
        let leftover = leftover.map(|left| super::Leftover { slot: None, ..left });
        self.transfers.discard(leftover);
        self.settle(Leg::Failed(lost))
    }

    fn settle(&self, leg: Leg) -> Item {
        let settled = self.transfers.settle(&self.device, &self.id, leg);
        settled.unwrap_or_else(|| Item {
            leg: Leg::Cancelled,
            until: None,
            ..self.first.clone()
        })
    }

    /// 收完了：核对，换成正式的名字。
    fn finish(&self, part: &mut Option<Part>) -> Item {
        let Some(Part { file, hash, .. }) = part.take() else {
            return self.settle(Leg::Failed(Lost::Other));
        };
        let Goods::File { name, sha256, .. } = &self.first.goods else {
            return self.settle(Leg::Failed(Lost::Other));
        };
        let same = hex(&hash.finalize()) == *sha256;
        let synced = if same { file.sync_all() } else { Ok(()) };
        // 关上才能改名和删除。
        drop(file);
        if !same {
            return self.fail(part, Lost::Mismatch);
        }
        if let Err(e) = synced {
            return self.fail(part, write_lost(&e));
        }
        let place = {
            let mut book = self.transfers.book();
            // 刚被取消了，或者设备撤销了。
            match book.find_mut(&self.device, &self.id) {
                Some(record) if !record.leg.is_over() => {
                    record.landing = true;
                    (record.folder.clone()).map(|folder| (folder, record.part.clone()))
                }
                _ => None,
            }
        };
        let Some((folder, from)) = place else {
            return self.settle(Leg::Cancelled);
        };
        match self.land(&folder, &from, name) {
            Ok(()) => {
                let mut book = self.transfers.book();
                super::take_leftover(&mut book, &self.device, &self.id);
                drop(book);
                self.settle(Leg::Done)
            }
            Err(lost) => {
                self.set_path(None);
                self.fail(part, lost)
            }
        }
    }

    fn set_path(&self, path: Option<PathBuf>) {
        let mut book = self.transfers.book();
        if let Some(record) = book.find_mut(&self.device, &self.id) {
            record.path = path;
        }
    }

    /// 把收完的文件换成正式的名字，不覆盖已有的，也不经过链接。
    ///
    /// 先存下要叫什么再动手：刚改好名就断电的话，重启以后看得出已经收下了，不会再收一遍。
    fn land(&self, folder: &Path, part: &str, name: &str) -> Result<(), Lost> {
        let from = (folder::pending(folder).map_err(|_| Lost::NoFolder)?).join(part);
        for n in 0..NAMES {
            let to = folder.join(numbered(name, n));
            if std::fs::symlink_metadata(&to).is_ok() {
                continue;
            }
            self.set_path(Some(to.clone()));
            if let Err(e) = self.transfers.save(&self.device) {
                return Err(write_lost(&e));
            }
            // 先用空文件占住名字：已经有的（包括链接）会失败，随后换掉的一定是自己刚建的。
            match File::create_new(&to) {
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(write_lost(&e)),
            }
            if let Err(e) = rename(&from, &to) {
                let _ = std::fs::remove_file(&to);
                return Err(write_lost(&e));
            }
            return Ok(());
        }
        Err(Lost::Unwritable)
    }
}

/// 改名。Windows 上杀毒软件可能正在看刚写好的文件，等一会儿再试。
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Err(e) if cfg!(windows) && e.kind() == ErrorKind::PermissionDenied && tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            done => return done,
        }
    }
}

pub(super) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

impl Incoming for Receiving {
    fn have(&self) -> u64 {
        self.have
    }

    fn take(&mut self, bytes: &[u8]) -> Option<Item> {
        let slot = Arc::clone(&self.slot);
        let mut slot = slot.lock();
        if let Some(item) = self.check() {
            return Some(item);
        }
        let size = match self.first.goods {
            Goods::File { size, .. } => size,
            Goods::Text(_) => 0,
        };
        let Some(part) = &mut *slot else {
            return Some(self.fail(&mut slot, Lost::Other));
        };
        // 比说好的还多，内容不可能对得上。
        if bytes.len() as u64 > size - part.have.min(size) {
            return Some(self.fail(&mut slot, Lost::Mismatch));
        }
        if let Err(e) = part.file.write_all(bytes) {
            return Some(self.fail(&mut slot, write_lost(&e)));
        }
        part.hash.update(bytes);
        part.have += bytes.len() as u64;
        self.have = part.have;
        if self.have == size {
            return Some(self.finish(&mut slot));
        }
        if !bytes.is_empty() {
            (self.transfers).progress(&self.device, &self.id, self.have);
        }
        None
    }

    fn over(&mut self) -> Option<Item> {
        self.check()
    }
}

impl Drop for Receiving {
    fn drop(&mut self) {
        // 换了连接的话，`slot` 已经是别人在用。
        self.transfers.let_go(&self.device, &self.id, self.hold);
    }
}
