//! 设备互传：和手机互相发文字和文件，和 Agent 对话分开。约定在 `alula-remote` 的 `protocol/README.md` 第 12 节。
//!
//! [`Transfers`] 是全部规则和记录，手机那一边经 [`alula_remote::Courier`] 在连接的线程上用它，界面直接用它：发东西、
//! 取消、按设备看记录。没有窗口也能用。
//!
//! - **收**：先写进接收文件夹里的 `.pending`，大小和 SHA-256 都对了才换成正式的名字，重名加编号，不自动打开。
//! - **发**：只记原文件在哪里，不复制；轮到传时没了或变了就是没发成。
//! - 没传完的，断线、重启以后接着传；没有动静满 7 天就不等了。
//! - 记录在状态目录的 `transfers` 里，每台设备一个文件，撤销设备时一起删掉。
//!
//! 加锁的先后：先是一个文件的 `Slot`，再是 `Book`，不能反过来。读写文件时不占着 `Book`。

#![allow(
    clippy::disallowed_methods,
    reason = "只读写本机的接收文件夹、状态目录和用户选的本机文件"
)]

mod courier;
pub mod folder;
mod incoming;
mod name;
mod outgoing;
mod preview;
mod record;

use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use alula_remote::utc::millis;
use alula_remote::{Goods, Item, Leg, Lost, Nudge, TRANSFER_BYTES, TRANSFER_TEXT};

pub use folder::FolderProblem;
pub use record::Record;

use incoming::Slot;

/// 没有动静时最多等这么久。
const KEEP: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// 每台设备最多留这么多条记录，再多就去掉最早结束的。
const RECORDS: usize = 500;
/// 每台设备的记录里，文字加起来最多这么多字节。
const TEXTS: usize = 4 * 1024 * 1024;
/// 每台设备最多有这么多条没结束的。
const PENDING: usize = 200;
/// 收完以后磁盘至少还要剩这么多。
const RESERVE: u64 = 256 * 1024 * 1024;
/// 进度至少隔这么久才告诉大家一次。
const PROGRESS: Duration = Duration::from_millis(500);

/// 不能发的原因；这时没有留下记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unsent {
    /// 文字是空的。
    Empty,
    /// 文字或文件太大。
    TooLarge,
    /// 不是文件，或者读不了。
    NotFile,
    /// 等着传的太多了。
    TooMany,
    /// 记录没能存下，附上系统给的原因。
    Unsaved(String),
}

/// 文件夹所在的盘还剩多少。
type Free = Box<dyn Fn(&Path) -> io::Result<u64> + Send + Sync>;

/// 外面的世界，测试里换成假的。
struct World {
    /// 现在的 Unix 毫秒。
    clock: Box<dyn Fn() -> u64 + Send + Sync>,
    free: Free,
    /// 单个文件的上限。
    most: u64,
}

impl World {
    fn real() -> Self {
        Self {
            clock: Box::new(|| millis(SystemTime::now())),
            free: Box::new(folder::free),
            most: TRANSFER_BYTES,
        }
    }
}

/// 全部记录和正在进行的。
#[derive(Default)]
struct Book {
    /// 各台设备的记录，旧的在前。
    shelves: HashMap<String, Vec<Record>>,
    /// 设备上次打招呼时说它会不会互传。
    able: HashMap<String, bool>,
    /// 正在收的文件。
    slots: HashMap<(String, String), Arc<Slot>>,
    /// 用户设的接收文件夹。
    folder: Option<PathBuf>,
    rev: u64,
    hold: u64,
}

impl Book {
    fn find(&self, device: &str, id: &str) -> Option<&Record> {
        self.shelves.get(device)?.iter().find(|r| r.id == id)
    }

    fn find_mut(&mut self, device: &str, id: &str) -> Option<&mut Record> {
        let shelf = self.shelves.get_mut(device)?;
        shelf.iter_mut().find(|r| r.id == id)
    }

    /// 改一条，记下它变了。
    fn change(
        &mut self,
        device: &str,
        id: &str,
        change: impl FnOnce(&mut Record),
    ) -> Option<&Record> {
        let rev = self.rev + 1;
        let record = self.find_mut(device, id)?;
        change(record);
        record.rev = rev;
        self.rev = rev;
        self.find(device, id)
    }

    /// 加一条，去掉多出来的旧记录。
    fn add(&mut self, device: &str, mut record: Record) -> Option<&Record> {
        let shelf = self.shelves.entry(device.to_owned()).or_default();
        // 淘汰时总保留最新一条，重启后也从它续号。
        record.seq = shelf.last().map_or(1, |last| last.seq + 1);
        if record.seq > record::MAX_SEQ {
            return None;
        }
        self.rev += 1;
        record.rev = self.rev;
        shelf.push(record);
        loop {
            let texts: usize = shelf.iter().map(Record::text_len).sum();
            if shelf.len() <= RECORDS && texts <= TEXTS {
                break;
            }
            let last = shelf.len() - 1;
            let Some(old) = shelf[..last].iter().position(|r| r.leg.is_over()) else {
                break;
            };
            shelf.remove(old);
        }
        shelf.last()
    }

    fn unfinished(&self, device: &str) -> usize {
        let shelf = self.shelves.get(device).into_iter().flatten();
        shelf.filter(|r| !r.leg.is_over()).count()
    }
}

struct Shared {
    /// 记录存在哪里。
    dir: PathBuf,
    /// 系统的「下载」目录。
    downloads: Option<PathBuf>,
    world: World,
    book: Mutex<Book>,
    /// 写记录的过程，一次只有一个；先占它再占 `book`。服务停了以后是真，不再写。
    saving: Mutex<bool>,
    nudge: Mutex<Option<Arc<Nudge>>>,
}

/// 互传的规则和记录。复制的是同一份。
#[derive(Clone)]
pub struct Transfers(Arc<Shared>);

impl std::fmt::Debug for Transfers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Transfers(..)")
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

const fn keep() -> u64 {
    KEEP.as_millis() as u64
}

/// 没收完的文件在哪里，要在放开 [`Book`] 以后删。
struct Leftover {
    folder: PathBuf,
    part: String,
    slot: Option<Arc<Slot>>,
}

impl Leftover {
    fn delete(self) {
        let mut slot = self.slot.as_deref().map(Slot::lock);
        // 关上再删。
        if let Some(open) = &mut slot {
            **open = None;
        }
        if let Ok(dir) = folder::pending(&self.folder) {
            let _ = std::fs::remove_file(dir.join(&self.part));
        }
    }
}

impl Transfers {
    /// 记录存在目录 `dir` 里；`downloads` 是系统的「下载」目录，见 [`folder::downloads`]。服务启动以前是空的。
    pub fn new(dir: PathBuf, downloads: Option<PathBuf>) -> Self {
        Self::in_world(dir, downloads, World::real())
    }

    fn in_world(dir: PathBuf, downloads: Option<PathBuf>, world: World) -> Self {
        Self(Arc::new(Shared {
            dir,
            downloads,
            world,
            book: Mutex::default(),
            saving: Mutex::default(),
            nudge: Mutex::default(),
        }))
    }

    // ---- 界面用的 ----

    /// 和设备 `device` 之间的记录，旧的在前。
    pub fn records(&self, device: &str) -> Vec<Record> {
        self.book().shelves.get(device).cloned().unwrap_or_default()
    }

    /// 和设备 `device` 之间有几条还没结束。
    pub fn unfinished(&self, device: &str) -> usize {
        self.book().unfinished(device)
    }

    /// 设备上的 App 会不会互传；这次启动以后还没连上过时为 `None`。
    pub fn is_able(&self, device: &str) -> Option<bool> {
        self.book().able.get(device).copied()
    }

    /// 每次有变化就不一样，用来判断要不要重画。
    pub fn version(&self) -> u64 {
        self.book().rev
    }

    /// 改接收文件夹，`None` 是默认的。只管以后收的，正在收的还放在原来的地方。
    pub fn set_folder(&self, folder: Option<PathBuf>) {
        self.book().folder = folder;
    }

    /// 现在的接收文件夹；默认的那个可能还没建。
    ///
    /// # Errors
    ///
    /// 不能用时返回原因。
    pub fn folder(&self) -> Result<PathBuf, FolderProblem> {
        self.find_folder(false)
    }

    /// 同 [`Self::folder`]，还写一个临时文件试试能不能写。要读写磁盘，不要在界面线程上调用。
    ///
    /// # Errors
    ///
    /// 不能用时返回原因。
    pub fn check_folder(&self) -> Result<PathBuf, FolderProblem> {
        let folder = self.folder()?;
        // 默认的那个收第一个文件时才建。
        if folder.is_dir() {
            folder::try_writing(&folder)?;
        }
        Ok(folder)
    }

    fn find_folder(&self, create: bool) -> Result<PathBuf, FolderProblem> {
        let set = self.book().folder.clone();
        folder::find(set.as_deref(), self.0.downloads.as_deref(), create)
    }

    /// 给设备发一段文字，返回编号。它不在线时等它连上。
    ///
    /// # Errors
    ///
    /// 不能发时返回原因。
    pub fn send_text(&self, device: &str, text: &str) -> Result<String, Unsent> {
        self.send_reply(device, text, None)
    }

    /// Send quoted text with a reference to its original item.
    ///
    /// # Errors
    /// Returns the same validation and storage errors as [`Self::send_text`].
    pub fn send_reply(
        &self,
        device: &str,
        text: &str,
        reply_to: Option<String>,
    ) -> Result<String, Unsent> {
        if text.trim().is_empty() {
            return Err(Unsent::Empty);
        }
        if text.len() > TRANSFER_TEXT {
            return Err(Unsent::TooLarge);
        }
        self.send(device, Goods::Text(text.to_owned()), |r| {
            r.reply_to = reply_to
        })
    }

    /// 给设备发文件，返回各个的编号，和 `files` 一一对应。只记下在哪里，不复制；先在后台算 SHA-256，算完设备才看得到。
    /// 要读磁盘上的大小和时间，网络盘上可能慢，不要在界面线程上调用。
    pub fn send_files(&self, device: &str, files: &[PathBuf]) -> Vec<Result<String, Unsent>> {
        self.send_with_mode(device, files, false)
    }

    /// Keep originals intact, optionally suppressing media previews.
    pub fn send_with_mode(
        &self,
        device: &str,
        files: &[PathBuf],
        as_file: bool,
    ) -> Vec<Result<String, Unsent>> {
        let sent: Vec<_> = (files.iter())
            .map(|file| self.send_file(device, file, as_file))
            .collect();
        let new = sent.iter().flatten().cloned();
        self.prepare_later(new.map(|id| (device.to_owned(), id)).collect());
        sent
    }

    fn send_file(&self, device: &str, file: &Path, as_file: bool) -> Result<String, Unsent> {
        let file = std::path::absolute(file).map_err(|_| Unsent::NotFile)?;
        let (size, modified) = outgoing::stamp(&file).ok_or(Unsent::NotFile)?;
        if size > self.0.world.most {
            return Err(Unsent::TooLarge);
        }
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let name = match name::shown(&name) {
            empty if empty.is_empty() => "file".to_owned(),
            name => name,
        };
        let sha256 = String::new();
        let goods = Goods::File { name, size, sha256 };
        self.send(device, goods, |record| {
            record.as_file = as_file;
            record.path = Some(file);
            record.modified = modified;
            record.preparing = true;
        })
    }

    fn send(
        &self,
        device: &str,
        goods: Goods,
        fill: impl FnOnce(&mut Record),
    ) -> Result<String, Unsent> {
        let id = new_id().map_err(|e| Unsent::Unsaved(e.to_string()))?;
        let mut record = Record::new(id.clone(), false, self.now(), goods);
        fill(&mut record);
        {
            let mut book = self.book();
            if book.unfinished(device) >= PENDING {
                return Err(Unsent::TooMany);
            }
            book.add(device, record).ok_or(Unsent::TooMany)?;
        }
        if let Err(error) = self.save(device) {
            self.remove(device, &id);
            return Err(Unsent::Unsaved(error.to_string()));
        }
        self.nudge();
        Ok(id)
    }

    /// 取消一条，收的和发的都行；已经结束的，或者已经收完、正在改成正式名字的不变。返回有没有取消。
    pub fn cancel_item(&self, device: &str, id: &str) -> bool {
        let leftover = {
            let mut book = self.book();
            let Some(record) = book.find(device, id) else {
                return false;
            };
            if record.leg.is_over() || record.landing {
                return false;
            }
            book.change(device, id, |r| r.leg = Leg::Cancelled);
            take_leftover(&mut book, device, id)
        };
        self.discard(leftover);
        let _ = self.save(device);
        self.nudge();
        true
    }

    /// 不再等太久没有动静的。隔一阵调用一次就行。
    pub fn sweep(&self) {
        let now = self.now();
        let mut leftovers = Vec::new();
        let mut changed = Vec::new();
        {
            let mut book = self.book();
            let old: Vec<(String, String)> = (book.shelves.iter())
                .flat_map(|(device, shelf)| shelf.iter().map(move |r| (device, r)))
                .filter(|(_, r)| r.leg == Leg::Waiting && r.touched.saturating_add(keep()) <= now)
                .map(|(device, r)| (device.clone(), r.id.clone()))
                .collect();
            for (device, id) in old {
                book.change(&device, &id, |r| r.leg = Leg::Expired);
                leftovers.extend(take_leftover(&mut book, &device, &id));
                changed.push(device);
            }
        }
        if changed.is_empty() {
            return;
        }
        self.discard(leftovers);
        changed.sort_unstable();
        changed.dedup();
        for device in changed {
            let _ = self.save(&device);
        }
        self.nudge();
    }

    /// 测试用：直接放进一条记录。
    ///
    /// # Panics
    ///
    /// 该设备的记录序号已用尽时会 panic。
    #[cfg(any(test, feature = "test-support"))]
    pub fn stage(&self, device: &str, record: Record) {
        self.book().add(device, record).unwrap();
    }

    // ---- 共用的 ----

    fn book(&self) -> MutexGuard<'_, Book> {
        lock(&self.0.book)
    }

    fn now(&self) -> u64 {
        (self.0.world.clock)()
    }

    /// 告诉各连接和界面有变化。不能占着锁。
    fn nudge(&self) {
        let nudge = lock(&self.0.nudge).clone();
        if let Some(nudge) = nudge {
            nudge();
        }
    }

    /// 结束一条，返回它现在的样子；已经结束的不变。没收完的文件由调用方处理。
    fn settle(&self, device: &str, id: &str, leg: Leg) -> Option<Item> {
        let item = {
            let mut book = self.book();
            let record = book.find(device, id)?;
            if record.leg.is_over() {
                return Some(record.item(keep()));
            }
            let record = book.change(device, id, |r| {
                r.leg = leg;
                r.landing = false;
                if leg == Leg::Done {
                    r.have = r.size();
                }
            })?;
            record.item(keep())
        };
        let _ = self.save(device);
        self.nudge();
        Some(item)
    }

    /// 传了一些：记下进度，隔一会儿才告诉大家。
    fn progress(&self, device: &str, id: &str, have: u64) {
        let now = self.now();
        let due = {
            let mut book = self.book();
            let Some(record) = book.find_mut(device, id) else {
                return;
            };
            (record.have, record.touched) = (have, now);
            let due = record.told.is_none_or(|last| last.elapsed() >= PROGRESS);
            if due {
                book.change(device, id, |r| r.told = Some(Instant::now()));
            }
            due
        };
        if due {
            self.nudge();
        }
    }

    /// 连接断开，编号是 `hold` 的这一趟没传完。
    fn let_go(&self, device: &str, id: &str, hold: u64) {
        {
            let mut book = self.book();
            let mine = |r: &Record| r.hold == hold && r.leg == Leg::Moving && !r.landing;
            if !book.find(device, id).is_some_and(mine) {
                return;
            }
            book.change(device, id, |r| r.leg = Leg::Waiting);
            book.slots.remove(&(device.to_owned(), id.to_owned()));
        }
        let _ = self.save(device);
        self.nudge();
    }

    /// 编号是 `hold` 的这一趟还算不算数；不算时返回那条记录现在的样子，`last` 是它不在了时用的。
    fn check(&self, device: &str, id: &str, hold: u64, last: &Item) -> Option<Item> {
        let book = self.book();
        match book.find(device, id) {
            Some(record) if record.hold == hold && !record.leg.is_over() => None,
            Some(record) => Some(record.item(keep())),
            None => Some(Item {
                leg: Leg::Cancelled,
                until: None,
                ..last.clone()
            }),
        }
    }

    /// 去掉一条没能存下的。
    fn remove(&self, device: &str, id: &str) {
        let leftover = {
            let mut book = self.book();
            let leftover = take_leftover(&mut book, device, id);
            if let Some(shelf) = book.shelves.get_mut(device) {
                shelf.retain(|r| r.id != id);
            }
            leftover
        };
        self.discard(leftover);
    }

    /// 删掉没收完的文件。正在写的要等它写完这一段，可能要等落盘，放到后台去等。
    fn discard(&self, leftovers: impl IntoIterator<Item = Leftover>) {
        for left in leftovers {
            match left.slot.as_deref().is_some_and(Slot::is_busy) {
                true => winc_editor::background::spawn_blocking(move || left.delete()),
                false => left.delete(),
            }
        }
    }

    fn file_of(&self, device: &str) -> Option<PathBuf> {
        // 编号是 base64url，不会是路径；再看一眼，免得以后变了。
        let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
        (!device.is_empty() && device.bytes().all(plain))
            .then(|| self.0.dir.join(format!("{device}.json")))
    }

    /// 存下设备 `device` 的记录。
    fn save(&self, device: &str) -> io::Result<()> {
        let file = (self.file_of(device)).ok_or_else(|| io::Error::other("strange device id"))?;
        let ended = lock(&self.0.saving);
        if *ended {
            return Err(io::Error::other("the service has stopped"));
        }
        let text = {
            let book = self.book();
            // 已经撤销了：不要再写出来。
            let Some(shelf) = book.shelves.get(device) else {
                return Ok(());
            };
            record::write(shelf)
        };
        let dir = &self.0.dir;
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        // 文字是私人的内容，只给本人看；临时文件一创建就只有自己能读。
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(text.as_bytes())?;
        temp.as_file().sync_all()?;
        temp.persist(file).map_err(|e| e.error)?;
        Ok(())
    }
}

/// 一条记录没收完的文件，连同正在写它的。
fn take_leftover(book: &mut Book, device: &str, id: &str) -> Option<Leftover> {
    let slot = (book.slots).remove(&(device.to_owned(), id.to_owned()));
    let record = book.find_mut(device, id)?;
    let folder = record.folder.take()?;
    let part = std::mem::take(&mut record.part);
    Some(Leftover { folder, part, slot })
}

/// 写不进去是因为什么。
fn write_lost(error: &io::Error) -> Lost {
    match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Lost::NoSpace,
        _ => Lost::Unwritable,
    }
}

/// 随机的编号，也用作没收完的文件的名字。
fn new_id() -> io::Result<String> {
    alula_remote::random_id()
}

#[cfg(test)]
mod tests;
