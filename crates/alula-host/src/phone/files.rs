//! 手机上只读地看一段会话改了哪些文件、各自的差异，和会话目录里文件的内容。
//!
//! 改动从哪里来，和桌面一样有两种：
//!
//! - 平常的会话是它自己记下的改动，和输入框上方「改动」的列表相同（`Session::changes`）。
//! - 工作树任务的整个工作树都是它的，和建任务时的基准比，同「与基准分支比较」「与基准快照比较」；没提交的和未跟踪
//!   的也算，重启以后还在。用不了 `git`、没有可比的基准时照平常的会话。
//!
//! 主线程只记下要用的（[`Place`]、[`Edits`]），读盘和 `git` 都在后台。设备送来的路径一律先过
//! [`crate::inside`]；内容读磁盘上的，不看编辑器里没保存的。

use std::ops::Range;
use std::path::{Path, PathBuf};

use alula_remote::{Change, ChangedFile, Changes, FILE_TEXT, FileDiff, FileText, Unseen};
use winc_core::diff::{LineHunk, line_hunks, lines};
use winc_editor::folder_state::{FILE_LIMIT, FileState};
use winc_editor::format::Cancel;
use winc_editor::git::{self, Git};

use crate::chat::Session;
use crate::chat::tools::commands::Doubt;
use crate::chat::tools::{FileSnapshot, SessionChange};
use crate::inside;
use crate::tools::FindGit;

/// 最多列出几个文件。
const MOST: usize = 500;
/// 差异里每处改动前后各留几行。
const CONTEXT: usize = 3;

/// 工作树任务和什么比。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Base {
    /// 从这个分支建的：和它分叉的地方比。
    Branch(String),
    /// 建任务时的快照提交。
    Snapshot(String),
}

/// 一段会话的目录，和能看哪里的文件。
#[derive(Debug, Clone)]
pub(crate) struct Place {
    /// 会话的目录，相对路径从它算起。
    dir: PathBuf,
    /// 是自己的工作树时，能看整个工作树；不是时只能看 `dir`。
    own: bool,
    base: Option<Base>,
}

impl Session {
    /// 在哪里看这段会话的文件。
    pub(crate) fn phone_place(&self) -> Place {
        let worker = self.links.worker.as_deref();
        // 并入以后接着在指挥会话的目录里做，不是自己的工作树了。
        let snapshot = worker.is_some_and(|w| w.tree_root().is_some() && !w.integrated);
        let own = snapshot || worker.is_none() && self.task.is_some();
        let base = self.task.as_ref().filter(|_| own).map(|task| &task.base);
        let base = match snapshot {
            true => base
                .filter(|b| git::is_commit_hash(b))
                .cloned()
                .map(Base::Snapshot),
            false => base.filter(|b| *b != "HEAD").cloned().map(Base::Branch),
        };
        Place {
            dir: self.dir.clone(),
            own,
            base,
        }
    }
}

impl Place {
    /// 能看哪个目录里的文件。
    fn root(&self) -> PathBuf {
        let tree = self.own.then(|| git::find_root(&self.dir)).flatten();
        tree.unwrap_or_else(|| self.dir.clone())
    }

    /// 会话目录里的 `path` 怎么写给设备；在外面的为 `None`。不访问磁盘。
    pub(crate) fn name(&self, path: &Path) -> Option<String> {
        inside::relative(&self.dir, &self.dir, path)
    }

    fn find(&self, path: &str) -> Option<PathBuf> {
        inside::find(&self.dir, &self.root(), path).map(|file| file.real)
    }

    /// 文件 `path` 的内容，最多开头的 [`FILE_TEXT`] 字节；不在能看的目录里时为 `None`。
    pub(crate) fn read(&self, path: &str) -> Option<FileText> {
        let real = self.find(path)?;
        let size = winc_backend::fs::metadata(&real).ok()?.len;
        let most = u32::try_from(FILE_TEXT).ok()?;
        let (mut bytes, end) = winc_backend::fs::read_range(&real, 0, most).ok()?;
        // BM、GIF8 也可能是普通文本的开头。
        if crate::media::size_of(&bytes).is_some()
            && (bytes.contains(&0) || std::str::from_utf8(&bytes).is_err())
        {
            const MAX_IMAGE: u32 = winc_backend::fs::MAX_READ;
            let preview = if end {
                crate::media::file_preview(&bytes, FILE_TEXT)
            } else if size <= u64::from(MAX_IMAGE) {
                winc_backend::fs::read_range(&real, 0, MAX_IMAGE)
                    .ok()
                    .filter(|(_, complete)| *complete)
                    .and_then(|(data, _)| crate::media::file_preview(&data, FILE_TEXT))
            } else {
                None
            };
            return Some(FileText {
                path: path.to_owned(),
                size,
                text: Err(if preview.is_none() && !end {
                    Unseen::Large
                } else {
                    Unseen::Binary
                }),
                preview,
                cut: false,
            });
        }
        if !end {
            // 可能正好截在一个字的中间。
            let tail = bytes.len().saturating_sub(4);
            if let Some(at) = (tail..bytes.len())
                .rev()
                .find(|&at| bytes[at] & 0xC0 != 0x80)
                && std::str::from_utf8(&bytes[at..]).is_err()
            {
                bytes.truncate(at);
            }
        }
        Some(FileText {
            path: path.to_owned(),
            size,
            text: text_of(bytes),
            preview: None,
            cut: !end,
        })
    }
}

fn text_of(bytes: Vec<u8>) -> Result<String, Unseen> {
    if bytes.contains(&0) {
        return Err(Unseen::Binary);
    }
    let text = String::from_utf8(bytes).map_err(|_| Unseen::Binary)?;
    Ok(match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_owned(),
        None => text,
    })
}

/// 会话记下的一个改动。
#[derive(Debug, Clone)]
struct Edit {
    path: PathBuf,
    created: bool,
    /// 记下的最后一次是删掉。
    deleted: bool,
    lines: (usize, usize),
    guess: bool,
    /// 看差异时才带。
    original: Option<String>,
}

/// 会话自己记下的改动。
#[derive(Debug, Clone)]
pub(crate) struct Edits(Vec<Edit>);

impl Edits {
    /// 全部，不带原文。
    pub(crate) fn all(session: &Session) -> Self {
        Self(session.changes.iter().map(|c| edit(c, false)).collect())
    }

    /// 只要列表里写作 `path` 的那一个，带着原文。
    pub(crate) fn of(session: &Session, path: &str) -> Self {
        let place = session.phone_place();
        // 工作树的根要问磁盘，这里只按写法看；在后台再核对一次。
        let named = |c: &&SessionChange| place.name(&c.path).is_none_or(|name| name == path);
        let found = session.changes.iter().filter(named);
        Self(found.map(|c| edit(c, true)).collect())
    }

    /// 改过哪些文件。
    pub(crate) fn list(&self, place: &Place, git: &FindGit) -> Changes {
        let root = place.root();
        if let Some(tree) = tree(place, &root, git) {
            return Changes {
                base: Some(tree.name),
                more: tree.more,
                files: tree.files.into_iter().map(|file| file.shown).collect(),
            };
        }
        Changes {
            base: None,
            files: (self.0.iter().take(MOST))
                .map(|edit| edit.shown(place, &root))
                .collect(),
            more: self.0.len() > MOST,
        }
    }

    /// 列表里写作 `path` 的文件的差异；不在列表里，或者不能看时为 `None`。
    pub(crate) fn diff(self, place: &Place, path: &str, git: &FindGit) -> Option<FileDiff> {
        let root = place.root();
        let (file, old) = if let Some(tree) = tree(place, &root, git) {
            let found = tree
                .files
                .into_iter()
                .find(|file| file.shown.path == path)?;
            let old = match &found.old {
                None => Ok(String::new()),
                Some(old) => stored(&tree.git, &root, &tree.from, old),
            };
            (found.shown, old)
        } else {
            let shown = |edit: Edit| (edit.shown(place, &root), edit.original);
            let mut edits = self.0.into_iter().map(shown);
            let (file, original) = edits.find(|(file, _)| file.path == path)?;
            (file, original.ok_or(Unseen::Unknown))
        };
        if file.outside {
            return None;
        }
        let new = match file.change {
            Change::Delete => Ok(String::new()),
            _ => match FileState::read(&place.find(path)?) {
                FileState::Text(text) => Ok(text),
                FileState::Missing => Ok(String::new()),
                FileState::Other => Err(unseen(&place.find(path)?)),
            },
        };
        let diff = old.and_then(|old| Ok(unified(&old, &new?)));
        Some(FileDiff { file, diff })
    }
}

fn edit(change: &SessionChange, whole: bool) -> Edit {
    Edit {
        path: change.path.clone(),
        created: change.created,
        deleted: change.after == Some(FileSnapshot::Missing),
        lines: (change.added, change.deleted),
        guess: change.doubt != Doubt::None,
        original: change.original.clone().filter(|_| whole),
    }
}

impl Edit {
    fn shown(&self, place: &Place, root: &Path) -> ChangedFile {
        let name = inside::relative(&place.dir, root, &self.path);
        // 目录外面的不去碰磁盘。
        let gone = match name {
            Some(_) => winc_backend::fs::symlink_metadata(&self.path).is_err(),
            None => self.deleted,
        };
        ChangedFile {
            outside: name.is_none(),
            path: name.unwrap_or_else(|| self.path.display().to_string()),
            from: None,
            change: match (gone, self.created) {
                (true, _) => Change::Delete,
                (false, true) => Change::Add,
                (false, false) => Change::Update,
            },
            lines: Some(self.lines),
            guess: self.guess,
        }
    }
}

/// 不能当文字看的 `path` 是太大，还是不是文字。
fn unseen(path: &Path) -> Unseen {
    match winc_backend::fs::metadata(path) {
        Ok(meta) if meta.len > FILE_LIMIT => Unseen::Large,
        _ => Unseen::Binary,
    }
}

// ---- 工作树任务 ----

/// 工作树和基准的差别。
struct Tree {
    git: Git,
    /// 基准的提交。
    from: String,
    /// 显示的名字。
    name: String,
    files: Vec<TreeFile>,
    more: bool,
}

struct TreeFile {
    shown: ChangedFile,
    /// 在基准里的完整路径；新建的没有。
    old: Option<PathBuf>,
}

/// 工作树 `root` 和基准比；不是工作树任务、没有基准或 `git` 出错时为 `None`。
fn tree(place: &Place, root: &Path, git: &FindGit) -> Option<Tree> {
    let base = place.base.as_ref()?;
    let git = git()?;
    let cancel = Cancel::default();
    let resolve = |name: &str| git.resolve_revision(root, name, &cancel).ok();
    let (from, name) = match base {
        Base::Branch(name) => {
            let (base, head) = (resolve(&format!("refs/heads/{name}"))?, resolve("HEAD")?);
            (
                git.merge_base(root, &base, &head, &cancel).ok()?,
                name.clone(),
            )
        }
        Base::Snapshot(oid) => (resolve(oid)?, oid.chars().take(8).collect()),
    };
    let tracked = git.worktree_diff_files(root, &from, &cancel).ok()?;
    let status = git.status(root, &cancel).ok()?;
    let named = |path: &Path| inside::relative(&place.dir, root, path);
    let mut files: Vec<TreeFile> = Vec::new();
    let mut more = status.truncated;
    for file in tracked {
        let Some(path) = named(&file.path) else {
            continue;
        };
        let change = match file.change {
            git::Change::Added | git::Change::Untracked => Change::Add,
            git::Change::Deleted => Change::Delete,
            _ => Change::Update,
        };
        files.push(TreeFile {
            shown: ChangedFile {
                path,
                from: file.from.as_deref().and_then(named),
                change,
                lines: file.lines,
                guess: false,
                outside: false,
            },
            old: (change != Change::Add).then(|| file.from.unwrap_or(file.path)),
        });
    }
    for entry in status.entries.iter().filter(|e| e.untracked() && !e.is_dir) {
        if files.len() > MOST {
            break;
        }
        let Some(path) = named(&entry.path) else {
            continue;
        };
        // 基准里有、后来不跟踪了的，上面已经算过。
        if files.iter().any(|file| file.shown.path == path) {
            continue;
        }
        let lines = match FileState::read(&entry.path) {
            FileState::Text(text) => Some((lines(&text).len(), 0)),
            _ => None,
        };
        files.push(TreeFile {
            shown: ChangedFile {
                path,
                from: None,
                change: Change::Add,
                lines,
                guess: false,
                outside: false,
            },
            old: None,
        });
    }
    files.sort_by(|a, b| a.shown.path.cmp(&b.shown.path));
    more |= files.len() > MOST;
    files.truncate(MOST);
    Some(Tree {
        git,
        from,
        name,
        files,
        more,
    })
}

/// `path` 在提交 `from` 里的内容，换行符和检出时一样。
fn stored(git: &Git, root: &Path, from: &str, path: &Path) -> Result<String, Unseen> {
    match git.content_at(root, from, path, &Cancel::default()) {
        Ok(Some(bytes)) if bytes.len() as u64 > FILE_LIMIT => Err(Unseen::Large),
        Ok(Some(bytes)) => text_of(bytes),
        Ok(None) | Err(_) => Err(Unseen::Unknown),
    }
}

// ---- 差异 ----

/// 从 `old` 到 `new` 的统一格式的差异，没有文件头；没有差别时是空的。
fn unified(old: &str, new: &str) -> String {
    let hunks = line_hunks(old, new);
    let (old, new) = (lines(old), lines(new));
    let mut out = String::new();
    let mut at = 0;
    while at < hunks.len() {
        // 隔得近的合成一段。
        let near = |pair: &[LineHunk]| pair[1].old.start - pair[0].old.end <= CONTEXT * 2;
        let count = 1
            + (hunks[at..].windows(2))
                .take_while(|pair| near(pair))
                .count();
        let group = &hunks[at..at + count];
        at += count;
        let (first, last) = (&group[0], &group[count - 1]);
        let before = first.old.start.min(CONTEXT);
        let after = (old.len() - last.old.end).min(CONTEXT);
        let left = first.old.start - before..last.old.end + after;
        let right = first.new.start - before..last.new.end + after;
        out.push_str(&format!("@@ -{} +{} @@\n", span(&left), span(&right)));
        let mut seen = left.start;
        for hunk in group {
            put(&mut out, ' ', &old[seen..hunk.old.start]);
            put(&mut out, '-', &old[hunk.old.clone()]);
            put(&mut out, '+', &new[hunk.new.clone()]);
            seen = hunk.old.end;
        }
        put(&mut out, ' ', &old[seen..left.end]);
    }
    out
}

/// `起始行,行数`，行号从 1 起；空的写它前面那一行。
fn span(lines: &Range<usize>) -> String {
    let start = lines.start + usize::from(!lines.is_empty());
    format!("{start},{}", lines.len())
}

fn put(out: &mut String, mark: char, lines: &[&str]) {
    for line in lines {
        let text = line.trim_end_matches(['\r', '\n']);
        out.push(mark);
        out.push_str(text);
        out.push('\n');
        if text.len() == line.len() {
            out.push_str("\\ No newline at end of file\n");
        }
    }
}

#[cfg(test)]
mod tests;
