//! 对话里的工具块（运行的命令、读的文件、改的文件……）和本次会话改过的文件。
//!
//! 每个工具一块，收着时一行：标题、结果；点开看输出或差异。改文件的块右边有「差异」，在 Winc 的
//! 差异视图里比较「改之前」和「现在」。「改之前」取这个文件在本次会话里第一次被改之前的内容：
//! Claude 在工具结果里给出原文，Codex 只给差异，用差异从改后的内容倒推。

use std::path::{Path, PathBuf};

use alula_agent::chat::{FileChange, unpatch};
use winc_backend::fs;
use winc_i18n::t;

use super::{EntryKind, Session};
use crate::review::turn::Edit;

pub mod commands;
pub mod discard;

/// 工具块的输出最多显示这么多行。
const DETAIL_LINES: usize = 200;

/// 一个工具块。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    /// 标题：`$ cargo test`、`Read src/a.rs`、`修改 src/a.rs`。
    pub title: String,
    /// 结果：退出码、`+3 −1`、失败……
    pub result: String,
    /// 是否成功。
    pub ok: bool,
    /// 点开后显示的内容：输出或差异。
    pub detail: String,
    /// `detail` 是差异（加的行、删的行着色）。
    pub diff: bool,
    /// 改的文件：块上有「差异」按钮。
    pub file: Option<PathBuf>,
    /// 改的是哪个文件；续上以前的对话时也有，那时没有原文，`file` 是空的。
    pub edits: Option<PathBuf>,
    /// 点开了。
    pub open: bool,
    /// 这是思考过程（点开是思考的内容，按文字排而不是按代码）。
    pub thinking: bool,
}

/// 本次会话改过的一个文件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionChange {
    /// 文件的完整路径。
    pub path: PathBuf,
    /// 第一次改之前的内容：新建的文件为空；不知道时为 `None`。
    pub original: Option<String>,
    /// 本次会话里加了几行、删了几行（各次改动的差异相加）。
    pub added: usize,
    /// 删了几行。
    pub deleted: usize,
    /// 这个文件是本次会话新建的。
    pub created: bool,
    /// 最近一次写入后的磁盘状态。无法核实或两次改动不连续时为 `None`，禁止丢弃。
    pub after: Option<FileSnapshot>,
    /// 第几轮里记下的。
    turn: u64,
    /// 有多少把握是 Agent 改的。
    pub doubt: commands::Doubt,
}

/// 空文件、已删除的文件和无法读取的文件必须区分开。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileSnapshot {
    /// 文件的内容。
    Text(String),
    /// 文件不存在。
    Missing,
}

impl FileSnapshot {
    /// `path` 现在的样子；读不了、不是普通文件时为 `None`。
    pub fn read(path: &Path) -> Option<Self> {
        match fs::symlink_metadata(path) {
            Ok(info) if info.is_file() => fs::read_to_string(path).ok().map(Self::Text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Self::Missing),
            _ => None,
        }
    }
}

impl Session {
    /// 在对话末尾加一个工具块。
    pub(super) fn push_tool(&mut self, tool: Tool) {
        let title = tool.title.clone();
        self.push(EntryKind::Tool, title);
        if let Some(last) = self.entries.last_mut() {
            last.tool = Some(Box::new(tool));
        }
    }

    /// 记下改过的文件；已经记过的保留第一次的原文，行数累加。
    fn record_change(&mut self, path: &Path, edit: &FileChange, (added, deleted): (usize, usize)) {
        let after = FileSnapshot::read(path).filter(|state| match state {
            FileSnapshot::Missing => edit.kind == "delete",
            FileSnapshot::Text(_) if edit.kind == "delete" => false,
            FileSnapshot::Text(text) => match (&edit.written, &edit.original) {
                (Some(written), _) => written == text,
                (None, _) if edit.kind == "add" => false,
                // 同时拿到原文和补丁时，补丁以外的内容也必须对得上。
                (None, Some(original)) if edit.diff.starts_with("@@ ") => {
                    unpatch(text, &edit.diff).as_ref() == Some(original)
                }
                _ => true,
            },
        });
        let original = edit.original.clone().or_else(|| {
            let now = match after.as_ref()? {
                FileSnapshot::Text(text) => text.as_str(),
                FileSnapshot::Missing => "",
            };
            unpatch(now, &edit.diff)
        });
        let created = edit.kind == "add" && edit.original.as_deref() == Some("");
        self.record_turn_edit(&Edit {
            path,
            before: original.as_deref(),
            after: after.as_ref().map(|state| match state {
                FileSnapshot::Text(text) => text.as_str(),
                FileSnapshot::Missing => "",
            }),
            created,
            deleted: edit.kind == "delete",
        });
        let text = after.as_ref().map(|state| match state {
            FileSnapshot::Text(text) => text.as_str(),
            FileSnapshot::Missing => "",
        });
        let by = winc_editor::writes::Writer::Session(self.id);
        winc_editor::writes::note(path, original.as_deref(), text, by);
        match self.changes.iter_mut().find(|c| c.path == path) {
            Some(change) => {
                // 用户可能在两次 Agent 写入中间保存过。后来的写入不能抹掉这个冲突。
                let continuous = match &change.after {
                    Some(FileSnapshot::Text(text)) => !created && original.as_ref() == Some(text),
                    Some(FileSnapshot::Missing) => created,
                    None => false,
                };
                change.after = if continuous { after } else { None };
                change.added += added;
                change.deleted += deleted;
            }
            None => self.changes.push(SessionChange {
                path: path.to_path_buf(),
                created,
                original,
                after,
                added,
                deleted,
                turn: self.flow.turn(),
                doubt: Default::default(),
            }),
        }
    }
}

/// 截到 [`DETAIL_LINES`] 行。
pub(super) fn clip_lines(text: &str) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    if lines.len() <= DETAIL_LINES {
        return lines.join("\n");
    }
    let more = lines.len() - DETAIL_LINES;
    format!(
        "{}\n{}",
        lines[..DETAIL_LINES].join("\n"),
        t!("agent-chat-more-lines", count = more)
    )
}

/// 差异里加了几行、删了几行。
fn counts(diff: &str) -> (usize, usize) {
    let mut added = 0;
    let mut deleted = 0;
    // 统一格式只统计段内的行，整文件新增和删除没有文件头。
    let mut content = !diff.lines().any(|line| line.starts_with("@@ "));
    for line in diff.lines() {
        if line.starts_with("@@ ") {
            content = true;
        } else if content && line.starts_with('+') {
            added += 1;
        } else if content && line.starts_with('-') {
            deleted += 1;
        }
    }
    (added, deleted)
}

impl Session {
    /// 用完了一个别的工具。
    pub(super) fn step_done(&mut self, text: String, ok: bool, output: &str) {
        if self.backend == alula_agent::chat::Backend::Claude
            && ok
            && matches!(
                text.as_str(),
                "mcp__alula__delegate" | "mcp__alula__follow_up"
            )
        {
            return;
        }
        let result = if ok {
            String::new()
        } else {
            t!("agent-chat-failed").to_owned()
        };
        self.push_tool(Tool {
            title: super::wording::tool_title(&text).unwrap_or(text),
            result,
            ok,
            detail: clip_lines(output),
            diff: false,
            file: None,
            edits: None,
            open: false,
            thinking: false,
        });
    }

    /// 改了文件：记下原文，每个文件一块。
    pub fn files_changed(&mut self, changes: &[FileChange]) {
        for change in changes {
            // Agent 给的路径可能是相对于工作目录的。
            let path = self.dir.join(&change.path);
            let (added, deleted) = counts(&change.diff);
            self.record_change(&path, change, (added, deleted));
            self.push_change(path, change, (added, deleted), true);
        }
    }

    /// 续上的会话以前改过的文件：只显示，不算这次的改动，也没有原文可以比较。
    pub(super) fn past_files(&mut self, changes: &[FileChange]) {
        for change in changes {
            let path = self.dir.join(&change.path);
            self.push_change(path, change, counts(&change.diff), false);
        }
    }

    /// 改了一个文件的块；`compare` 时带「差异」按钮。
    fn push_change(
        &mut self,
        path: PathBuf,
        change: &FileChange,
        (added, deleted): (usize, usize),
        compare: bool,
    ) {
        let verb = match change.kind.as_str() {
            "add" => t!("agent-chat-tool-add"),
            "delete" => t!("agent-chat-tool-delete"),
            _ => t!("agent-chat-tool-update"),
        };
        let name = self.display_path(&path);
        self.push_tool(Tool {
            title: format!("{verb} {name}"),
            result: format!("+{added} −{deleted}"),
            ok: true,
            detail: clip_lines(&change.diff),
            diff: true,
            file: compare.then(|| path.clone()),
            edits: Some(path),
            open: false,
            thinking: false,
        });
    }

    /// 写在界面上的路径：工作目录里的写相对路径。
    pub fn display_path(&self, path: &Path) -> String {
        let shown = path.strip_prefix(&self.dir).unwrap_or(path);
        shown.display().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_skip_headers() {
        assert_eq!(counts("--- a\n+++ b\n@@ -1 +1 @@\n-x\n+y\n+z"), (2, 1));
        assert_eq!(counts("@@ -1 +1 @@\n---comment\n+++i"), (1, 1));
        assert_eq!(counts("+++i\n+"), (2, 0));
    }
}
