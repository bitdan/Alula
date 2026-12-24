//! 一个目录在某一刻的样子，和它后来变了哪些文件：Agent 的一轮开始时记一次，结束时比较一次。
//!
//! 在 Git 仓库里只问 `git status`：没有变化的文件不读，后来变了再从那时的 `HEAD` 里取原文；已经有
//! 未提交修改的、未跟踪的文件，当时就把内容留在内存里。全程只读，不碰暂存区、引用、储藏和对象库，
//! 所以没有用 `git::snapshot`（它要写对象、复制暂存区，仓库还没有提交或正在合并时也做不了）。
//!
//! 不在仓库里的目录逐个文件读一遍，只做小目录。遵守 `.gitignore`；二进制和大于 [`FILE_LIMIT`] 的
//! 文件跳过。文件太多、太慢时整个放弃，返回 `None`。

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use winc_backend::fs::{self, Stamp};

use crate::git::{Git, VersionContent, find_root};
use crate::tools::shell::process::Cancel;

/// 大于这么多字节的文件不管（取自调参，同行标记的上限）。
pub const FILE_LIMIT: u64 = 2 << 20;
/// 仓库里有未提交修改的文件最多这么多个，不在仓库里的目录最多这么多个文件。
/// 测试里取小一些，不用建几千个文件。
const MAX_FILES: usize = if cfg!(test) { 100 } else { 2_000 };
/// 留在内存里的内容合计最多这么多字节。
const MAX_BYTES: u64 = 32 << 20;
/// 开始时没有变化、后来变了的文件最多这么多个：再多就是切换了分支之类，不是要审查的改动。
const MAX_CHANGED: usize = 500;
/// 原文套用检出时的转换要逐个文件启动 `git`，多于这么多个时改为批量读取，换行符按现在的文件补。
const MAX_FILTERED: usize = 40;
/// 不在仓库里的目录最多读这么久。
const WALK_TIME: Duration = Duration::from_secs(3);

/// 一个文件的内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileState {
    /// 不存在。
    Missing,
    /// UTF-8 的文字。
    Text(String),
    /// 二进制、过大、读不了，或者不是普通文件。
    Other,
}

impl FileState {
    /// 磁盘上 `path` 现在的内容。
    pub fn read(path: &Path) -> Self {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_file() && meta.len <= FILE_LIMIT => {
                fs::read(path).map_or(Self::Other, Self::from_bytes)
            }
            Err(e) if fs::is_absent(&e) => Self::Missing,
            _ => Self::Other,
        }
    }

    fn from_bytes(bytes: Vec<u8>) -> Self {
        if bytes.contains(&0) {
            return Self::Other;
        }
        String::from_utf8(bytes).map_or(Self::Other, Self::Text)
    }

    /// 内容一样；只是换行符的写法不同也算一样。
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Text(a), Self::Text(b)) => {
                a == b
                    || a.bytes()
                        .filter(|b| *b != b'\r')
                        .eq(b.bytes().filter(|b| *b != b'\r'))
            }
            _ => self == other,
        }
    }

    fn size(&self) -> u64 {
        match self {
            Self::Text(text) => text.len() as u64,
            _ => 0,
        }
    }
}

/// 变了的一个文件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    /// 完整路径。
    pub path: PathBuf,
    /// 开始时的内容；说不准时为 `None`。
    pub before: Option<FileState>,
    /// 现在的内容。
    pub after: FileState,
    /// `before` 和当时磁盘上的一个字节不差，可以写回去。
    pub exact: bool,
}

/// 记下的一个文件。
#[derive(Debug)]
struct Kept {
    /// 内容；记的时候可能已经被这一轮改过时为 `None`。
    state: Option<FileState>,
    /// 大小和修改时间，不在仓库里的目录用它跳过没变的文件。
    stamp: Option<(u64, Stamp)>,
}

/// 目录在某一刻的样子。
#[derive(Debug)]
pub struct FolderState {
    root: PathBuf,
    /// 仓库用的 `git` 和那时的 `HEAD`（还没有提交时为 `None`）；不在仓库里时为 `None`。
    git: Option<(Git, Option<String>)>,
    /// 仓库里是和 `HEAD` 不同的文件，不在仓库里时是全部文件。
    files: HashMap<PathBuf, Kept>,
    /// 这一轮开始的时刻：之后写过的文件，记下的可能已经不是开始时的内容。
    since: SystemTime,
}

impl FolderState {
    /// `dir` 所在的仓库（不在仓库里时是 `dir` 自己）。
    pub fn root_of(dir: &Path) -> PathBuf {
        find_root(dir).unwrap_or_else(|| dir.to_path_buf())
    }

    /// 记下 `dir` 所在的仓库（不在仓库里时是 `dir` 自己）现在的样子；`since` 是这一轮开始的时刻。
    ///
    /// 在后台调用。远端的目录、没有可用的 `git`、文件太多或太慢时返回 `None`。
    pub fn capture(git: Option<&Git>, dir: &Path, since: SystemTime) -> Option<Self> {
        if winc_backend::is_remote(dir) || !fs::is_dir(dir) {
            return None;
        }
        let (root, git, paths) = match find_root(dir) {
            Some(root) => {
                let git = git?.clone();
                let (head, paths) = git.dirty_files(&root, MAX_FILES, &Cancel::default())?;
                (root, Some((git, head)), paths)
            }
            None => (dir.to_path_buf(), None, walk(dir)?),
        };
        let until = Instant::now() + WALK_TIME;
        let started = Stamp::from(since);
        let mut files = HashMap::new();
        let mut bytes = 0;
        for path in paths {
            let meta = fs::symlink_metadata(&path).ok();
            let late = (meta.and_then(|m| m.modified)).is_some_and(|m| m >= started);
            let state = FileState::read(&path);
            bytes += state.size();
            if bytes > MAX_BYTES || Instant::now() > until {
                return None;
            }
            let kept = Kept {
                state: (!late).then_some(state),
                stamp: meta.and_then(|m| Some((m.len, m.modified?))),
            };
            files.insert(path, kept);
        }
        Some(Self {
            root,
            git,
            files,
            since,
        })
    }

    /// 记下样子以后变了的文件，按路径排列；二进制和过大的不列。在后台调用，太多或出错时返回
    /// `None`。
    pub fn changes(&self) -> Option<Vec<Changed>> {
        let cancel = Cancel::default();
        let mut paths: BTreeSet<PathBuf> = self.files.keys().cloned().collect();
        match &self.git {
            Some((git, head)) => {
                let (now, dirty) = git.dirty_files(&self.root, MAX_FILES, &cancel)?;
                paths.extend(dirty);
                // 途中提交过、切换过分支：两个提交之间不同的文件也看一遍。
                if let Some(now) = now.filter(|now| Some(now) != head.as_ref()) {
                    paths.extend(git.names_between(&self.root, head.as_deref(), &now, &cancel)?);
                }
            }
            None => paths.extend(walk(&self.root)?),
        }
        let mut out = Vec::new();
        let mut clean = Vec::new();
        for path in paths {
            let Some(kept) = self.files.get(&path) else {
                clean.push(path);
                continue;
            };
            if self.git.is_none()
                && kept.stamp.is_some()
                && kept.stamp
                    == fs::symlink_metadata(&path)
                        .ok()
                        .and_then(|m| Some((m.len, m.modified?)))
            {
                continue;
            }
            let after = FileState::read(&path);
            out.push(Changed {
                path,
                before: kept.state.clone(),
                after,
                exact: true,
            });
        }
        if clean.len() > MAX_CHANGED {
            return None;
        }
        self.originals(clean, &mut out, &cancel)?;
        out.retain(|c| {
            let other = c.after == FileState::Other || c.before == Some(FileState::Other);
            !other && !c.before.as_ref().is_some_and(|b| b.same(&c.after))
        });
        self.doubt_old_files(&mut out);
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Some(out)
    }

    /// 开始时和 `HEAD` 一样的文件：原文从那时的 `HEAD` 里取；那里没有的是新建的。
    fn originals(
        &self,
        paths: Vec<PathBuf>,
        out: &mut Vec<Changed>,
        cancel: &Cancel,
    ) -> Option<()> {
        let missing = |path: PathBuf| Changed {
            after: FileState::read(&path),
            path,
            before: Some(FileState::Missing),
            exact: true,
        };
        let Some((git, Some(head))) = &self.git else {
            out.extend(paths.into_iter().map(missing));
            return Some(());
        };
        let wanted: Vec<(&str, &Path)> = paths.iter().map(|p| (&**head, &**p)).collect();
        let stored = git
            .contents_at(&self.root, &wanted, FILE_LIMIT, cancel)
            .ok()?;
        let few = stored
            .iter()
            .filter(|c| **c != VersionContent::Absent)
            .count()
            <= MAX_FILTERED;
        for (path, stored) in paths.into_iter().zip(stored) {
            let bytes = match stored {
                VersionContent::Absent => {
                    out.push(missing(path));
                    continue;
                }
                VersionContent::TooLarge(_) => continue,
                VersionContent::Bytes(bytes) => bytes,
            };
            let after = FileState::read(&path);
            let filtered = few
                .then(|| {
                    git.content_at(&self.root, head, &path, cancel)
                        .ok()
                        .flatten()
                })
                .flatten();
            let exact = filtered.is_some();
            let mut before = FileState::from_bytes(filtered.unwrap_or(bytes));
            if let (FileState::Text(before), FileState::Text(after)) = (&mut before, &after) {
                match_line_ends(before, after);
            }
            out.push(Changed {
                path,
                before: Some(before),
                after,
                exact,
            });
        }
        Some(())
    }

    /// 看着像新建、文件却比这一轮还老：原来被忽略着，或者从别处移来。当成新建的话丢弃时会把它
    /// 删掉，所以算作不知道原来的内容；由这一轮里不见了的文件改名而来的除外。
    fn doubt_old_files(&self, out: &mut [Changed]) {
        let gone: Vec<FileState> = (out.iter())
            .filter(|c| c.after == FileState::Missing)
            .filter_map(|c| c.before.clone())
            .collect();
        for change in out.iter_mut() {
            if change.before == Some(FileState::Missing)
                && older_than(&change.path, self.since)
                && !gone.iter().any(|g| g.same(&change.after))
            {
                change.before = None;
            }
        }
    }
}

/// 仓库里的文件和检出时的换行符可以不同（`core.autocrlf`），`git status` 不当成修改：`before` 照
/// `after` 的写法。
fn match_line_ends(before: &mut String, after: &str) {
    if !after.contains('\n') {
        return;
    }
    match (before.contains("\r\n"), after.contains("\r\n")) {
        (true, false) => *before = before.replace("\r\n", "\n"),
        (false, true) => *before = before.replace('\n', "\r\n"),
        _ => {}
    }
}

/// 文件在 `since` 之前就在了，之后也没写过。
#[allow(
    clippy::disallowed_methods,
    reason = "只看本机的文件，后端没有创建时间"
)]
fn older_than(path: &Path, since: SystemTime) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    // 不记创建时间的文件系统上只看修改时间。
    meta.modified().is_ok_and(|t| t < since) && meta.created().map_or(true, |t| t < since)
}

/// 不在仓库里的目录 `dir` 中的文件，遵守忽略规则；太多、太慢时返回 `None`。
fn walk(dir: &Path) -> Option<Vec<PathBuf>> {
    let until = Instant::now() + WALK_TIME;
    let mut files = Vec::new();
    for (seen, entry) in winc_search::walker(dir).build().enumerate() {
        if seen > MAX_FILES * 4 || files.len() >= MAX_FILES || Instant::now() > until {
            return None;
        }
        let Ok(entry) = entry else { continue };
        if entry.file_type().is_some_and(|kind| kind.is_file()) {
            files.push(entry.into_path());
        }
    }
    Some(files)
}

#[cfg(test)]
mod tests;
