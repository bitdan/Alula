//! 谁写过哪些文件：Agent 的一轮在跑时，记下本程序知道的每一次写入（用户在编辑器里保存、各段会话
//! 的编辑工具），好把它们和来历不明的改动（多半是 Agent 运行的命令）分开。
//!
//! 只记内容的指纹，不留内容；没有哪一轮在跑时什么也不记。别的程序的写入不知道，也就分不出来。

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::folder_state::{FILE_LIMIT, FileState};

/// 谁写的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writer {
    /// 用户，在本程序里。
    User,
    /// 编号为参数的 Agent 会话，用编辑工具。
    Session(u64),
}

/// 一次写入；指纹不知道时为 `None`。
#[derive(Debug)]
struct Write {
    path: PathBuf,
    before: Option<u64>,
    after: Option<u64>,
    by: Writer,
}

/// 正在跑的一轮。
#[derive(Debug)]
struct Entry {
    id: u64,
    session: u64,
    root: Option<PathBuf>,
    shared: bool,
}

#[derive(Debug)]
struct Journal {
    next: u64,
    watches: Vec<Entry>,
    writes: Vec<Write>,
}

static JOURNAL: Mutex<Journal> = Mutex::new(Journal {
    next: 0,
    watches: Vec::new(),
    writes: Vec::new(),
});

fn journal() -> MutexGuard<'static, Journal> {
    JOURNAL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 同一个文件的各种写法归成一种。
fn key(path: &Path) -> PathBuf {
    let path = crate::canonical_path(path);
    if cfg!(windows) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path
    }
}

/// `a` 和 `b` 是不是同一个文件；文件可以已经不在。
pub fn same_file(a: &Path, b: &Path) -> bool {
    a == b || key(a) == key(b)
}

/// 内容的指纹（FNV-1a）：换行符的写法和 BOM 不同的算一样，不存在的和空的也算一样。
fn print(bytes: &[u8]) -> u64 {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    (bytes.iter().filter(|b| **b != b'\r')).fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn state_print(state: &FileState) -> Option<u64> {
    match state {
        FileState::Missing => Some(print(b"")),
        FileState::Text(text) => Some(print(text.as_bytes())),
        FileState::Other => None,
    }
}

/// 磁盘上 `path` 现在的指纹。
fn disk_print(path: &Path) -> Option<u64> {
    match winc_backend::fs::metadata(path) {
        Ok(meta) if meta.len <= FILE_LIMIT => {
            (winc_backend::fs::read(path).ok()).map(|bytes| print(&bytes))
        }
        Err(e) if winc_backend::fs::is_absent(&e) => Some(print(b"")),
        _ => None,
    }
}

/// 记一次写入：`by` 把 `path` 从 `before` 写成了 `after`，不知道的为 `None`。
pub fn note(path: &Path, before: Option<&str>, after: Option<&str>, by: Writer) {
    if journal().watches.is_empty() {
        return;
    }
    let write = Write {
        path: key(path),
        before: before.map(|text| print(text.as_bytes())),
        after: after.map(|text| print(text.as_bytes())),
        by,
    };
    journal().writes.push(write);
}

/// 用户的一次写入，写之前由 [`saving`] 开始。
#[derive(Debug)]
pub struct Saving(Option<(PathBuf, Option<u64>)>);

/// 用户就要写 `path`：先记下它现在的内容，写完调用 [`Saving::done`]。
pub fn saving(path: &Path) -> Saving {
    if journal().watches.is_empty() || winc_backend::is_remote(path) {
        return Saving(None);
    }
    Saving(Some((path.to_path_buf(), disk_print(path))))
}

impl Saving {
    /// 写好了。
    pub fn done(self) {
        let Some((path, before)) = self.0 else {
            return;
        };
        let write = Write {
            after: disk_print(&path),
            path: key(&path),
            before,
            by: Writer::User,
        };
        journal().writes.push(write);
    }
}

/// 一轮里一个文件的变化从哪来。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Origin {
    /// 知道的写入正好把开始的内容变成了现在的内容，没有来历不明的改动。
    pub explained: bool,
    /// 这段会话的编辑工具写过。
    pub own: bool,
    /// 用户或者别的会话写过。
    pub others: bool,
}

/// 一轮从开始到比较完；丢弃时不再记。
#[derive(Debug)]
pub struct Watch {
    id: u64,
    session: u64,
    from: usize,
}

impl Watch {
    /// 会话 `session` 的一轮开始了。
    pub fn start(session: u64) -> Self {
        let mut journal = journal();
        journal.next += 1;
        let id = journal.next;
        journal.watches.push(Entry {
            id,
            session,
            root: None,
            shared: false,
        });
        Self {
            id,
            session,
            from: journal.writes.len(),
        }
    }

    /// 这一轮在 `root` 里；别的会话也有一轮在那里时，两边都记下。
    pub fn at(&self, root: &Path) {
        let root = key(root);
        let mut journal = journal();
        let mut shared = false;
        for other in &mut journal.watches {
            if other.session != self.session && other.root.as_ref() == Some(&root) {
                other.shared = true;
                shared = true;
            }
        }
        if let Some(own) = journal.watches.iter_mut().find(|w| w.id == self.id) {
            own.root = Some(root);
            own.shared |= shared;
        }
    }

    /// 这期间有别的会话在同一个目录里跑过。
    pub fn shared(&self) -> bool {
        (journal().watches.iter()).any(|w| w.id == self.id && w.shared)
    }

    /// `path` 从 `before` 变成 `after`，知道的写入说不说得通；`before` 不知道时为 `None`。
    pub fn explain(&self, path: &Path, before: Option<&FileState>, after: &FileState) -> Origin {
        let path = key(path);
        let missing = |state: &FileState| *state == FileState::Missing;
        let mut now = before.and_then(state_print);
        let mut origin = Origin {
            explained: true,
            own: false,
            others: false,
        };
        let journal = journal();
        for write in (journal.writes.iter().skip(self.from)).filter(|w| w.path == path) {
            origin.explained &= now.is_some() && now == write.before;
            now = write.after;
            match write.by {
                Writer::Session(id) if id == self.session => origin.own = true,
                _ => origin.others = true,
            }
        }
        origin.explained &= now.is_some() && now == state_print(after);
        // 不存在的和空的指纹一样：没人写过时，新建、删除一个空文件要另外看。
        if !origin.own && !origin.others {
            origin.explained &= before.is_some_and(missing) == missing(after);
        }
        origin
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let mut journal = journal();
        journal.watches.retain(|w| w.id != self.id);
        if journal.watches.is_empty() {
            journal.writes.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> FileState {
        FileState::Text(text.into())
    }

    #[test]
    fn known_writes_explain_a_change_and_gaps_do_not() {
        let dir = crate::test_util::scratch("writes-known");
        let path = dir.join("a.txt");
        let watch = Watch::start(9001);
        let explain = |before: &str, after: &str| {
            let o = watch.explain(&path, Some(&text(before)), &text(after));
            (o.explained, o.own, o.others)
        };
        assert_eq!(explain("a\n", "b\n"), (false, false, false));

        // 用户保存：写之前、写之后都从磁盘上读。
        std::fs::write(&path, "a\r\n").unwrap();
        let saving = saving(&path);
        std::fs::write(&path, "b\n").unwrap();
        saving.done();
        assert_eq!(explain("a\n", "b\n"), (true, false, true));
        assert_eq!(explain("a\n", "c\n"), (false, false, true), "后来又变了");
        assert_eq!(explain("z\n", "b\n"), (false, false, true), "先变过一次");

        note(&path, Some("b\n"), Some("c\n"), Writer::Session(9001));
        assert_eq!(explain("a\n", "c\n"), (true, true, true));
        note(&path, Some("c\n"), None, Writer::Session(9001));
        assert!(
            !watch
                .explain(&path, Some(&text("a\n")), &text("c\n"))
                .explained
        );
    }

    #[test]
    fn an_empty_file_made_by_nobody_is_still_a_change() {
        let watch = Watch::start(9002);
        let path = Path::new("made-by-nobody.txt");
        let explained = |before: &FileState, after: &FileState| {
            watch.explain(path, Some(before), after).explained
        };
        assert!(!explained(&FileState::Missing, &text("")));
        assert!(!explained(&text(""), &FileState::Missing));
        assert!(explained(&text(""), &text("")));
        assert!(!watch.explain(path, None, &text("")).explained);
    }

    #[test]
    fn two_sessions_in_one_folder_know_of_each_other() {
        let one = crate::test_util::scratch("writes-one");
        let two = crate::test_util::scratch("writes-two");
        let (a, b) = (Watch::start(9003), Watch::start(9004));
        a.at(&one);
        b.at(&two);
        assert!(!a.shared() && !b.shared());
        let c = Watch::start(9005);
        c.at(&one);
        assert!(a.shared() && c.shared() && !b.shared());
        // 同一段会话的上一轮还没比较完时，不算别的会话。
        let next = Watch::start(9004);
        next.at(&two);
        assert!(!b.shared() && !next.shared());
    }
}
