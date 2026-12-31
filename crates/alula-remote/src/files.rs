//! 会话改了哪些文件、一个文件的差异和内容（约定第 5 节「改动和文件」）。只读。
//!
//! 路径是设备送来的，能不能看由调用方核对。

use crate::limits::{FILE_TEXT, LINE};
use crate::session::Change;
use crate::write::{Object, clip};

/// 一段会话改过的文件。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// 和哪个分支或提交的分叉点比的；是这次会话记下的改动时为 `None`。
    pub base: Option<String>,
    /// 改过的文件。
    pub files: Vec<ChangedFile>,
    /// 太多，没有列全。
    pub more: bool,
}

/// 改过的一个文件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    /// 路径，看差异和内容时原样送回。
    pub path: String,
    /// 改名以前的路径。
    pub from: Option<String>,
    /// 怎么改的。
    pub change: Change,
    /// 加了几行、删了几行；二进制的没有。
    pub lines: Option<(usize, usize)>,
    /// 可能是命令改的，也可能是别的程序。
    pub guess: bool,
    /// 不在会话的目录里，看不了差异和内容。
    pub outside: bool,
}

/// 看不了内容的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unseen {
    /// 二进制，或者不是 UTF-8 的文字。
    Binary,
    /// 太大。
    Large,
    /// 不知道改之前是什么。
    Unknown,
}

impl Unseen {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            Unseen::Binary => "binary",
            Unseen::Large => "large",
            Unseen::Unknown => "unknown",
        }
    }
}

/// 一个文件的差异。
#[derive(Clone, PartialEq, Eq)]
pub struct FileDiff {
    /// 哪个文件。
    pub file: ChangedFile,
    /// 统一格式的差异，或者为什么没有。太长时由这里截断。
    pub diff: Result<String, Unseen>,
}

/// 一个文件的内容。
#[derive(Clone, PartialEq, Eq)]
pub struct FileText {
    /// 路径。
    pub path: String,
    /// 整个文件有多少字节。
    pub size: u64,
    /// 内容，或者为什么没有。只给开头的 [`FILE_TEXT`] 字节就够了。
    pub text: Result<String, Unseen>,
    /// 图片预览的标准 Base64；不写入调试输出。
    pub preview: Option<String>,
    /// `text` 只是开头的一段。
    pub cut: bool,
}

/// 内容是用户的代码，`Debug` 不显示。
impl std::fmt::Debug for FileDiff {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FileDiff(..)")
    }
}

/// 内容是用户的代码，`Debug` 不显示。
impl std::fmt::Debug for FileText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FileText(..)")
    }
}

impl ChangedFile {
    fn write(&self) -> Object {
        let lines = self
            .lines
            .map(|(added, deleted)| (added as u64, deleted as u64));
        let mut out = Object::new()
            .text("path", &self.path)
            .maybe_text("from", self.from.as_deref())
            .text("change", self.change.name())
            .maybe_number("added", lines.map(|l| l.0))
            .maybe_number("deleted", lines.map(|l| l.1));
        // 少见的才写。
        for (key, on) in [("guess", self.guess), ("outside", self.outside)] {
            if on {
                out = out.flag(key, true);
            }
        }
        out
    }
}

impl Changes {
    pub(crate) fn json(&self) -> String {
        Object::new()
            .maybe_text("base", self.base.as_deref().map(|base| clip(base, LINE)))
            .list("files", self.files.iter().map(|file| file.write().done()))
            .flag("more", self.more)
            .done()
    }
}

/// 在一行的末尾截断；一行就超过上限时截在字符之间。
fn clip_at_line(text: &str) -> &str {
    let clipped = clip(text, FILE_TEXT);
    match clipped.rfind('\n') {
        Some(at) if clipped.len() < text.len() => &clipped[..=at],
        _ => clipped,
    }
}

impl FileDiff {
    pub(crate) fn json(&self) -> String {
        let out = self.file.write();
        match &self.diff {
            Ok(diff) => {
                let shown = clip_at_line(diff);
                let cut = (shown.len() < diff.len()).then_some(diff.len() as u64);
                out.text("diff", shown).maybe_number("cut", cut)
            }
            Err(why) => out.text("why", why.name()),
        }
        .done()
    }
}

impl FileText {
    pub(crate) fn json(&self) -> String {
        let out = Object::new()
            .text("path", &self.path)
            .number("size", self.size);
        match &self.text {
            Err(Unseen::Binary) => out
                .text("why", "binary")
                .maybe_text("preview", self.preview.as_deref()),
            Ok(text) => {
                let shown = match self.cut {
                    // 已经是开头的一段：最后一行多半不完整。
                    true => &text[..text.rfind('\n').map_or(text.len(), |at| at + 1)],
                    false => text,
                };
                let shown = clip_at_line(shown);
                let cut = (self.cut || shown.len() < text.len()).then_some(self.size);
                out.text("text", shown).maybe_number("cut", cut)
            }
            Err(why) => out.text("why", why.name()),
        }
        .done()
    }
}
