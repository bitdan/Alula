//! 这一轮改了什么：最近一次改过文件的那一轮里，各文件最初的内容、Agent 写过的行。
//!
//! 「查看本轮改动」把各文件在这一轮开始时和现在的内容依次排在合并差异标签里
//! （`crate::app::git::combined`）；编辑区行号栏左边的细条标出 Agent 写过的行，「上一处 / 下一处
//! Agent 改动」在它们之间跳，可以跨文件。和 Git 的改动标记各算各的。
//!
//! Agent 写过的行跟着文字走：记下它最近一次写完的内容和其中写过的行，文字再变时逐行对过去，用户
//! 后来改过的行对不上，就不再算 Agent 的。

use std::ops::Range;
use std::path::{Path, PathBuf};

use winc_core::diff::{LineHunk, line_hunks};

use crate::app::agent::chat::Session;

pub(in crate::app::agent) mod commands;
mod ui;
pub(super) use ui::TurnMarks;

/// 一轮里的改动。
#[derive(Debug, Default)]
pub(crate) struct Turn {
    /// 第几轮，见 `Flow::turn`。
    serial: u64,
    /// 每记一次改动加一。
    revision: u64,
    files: Vec<TurnFile>,
}

/// 一轮里改过的一个文件。
#[derive(Debug)]
struct TurnFile {
    /// 完整路径，照 Agent 给的写法；和编辑器里的文档比较前先换成 `Editor::document_path`。
    path: PathBuf,
    /// 这一轮第一次改之前的内容；不知道时为 `None`。
    original: Option<String>,
    /// 这一轮新建的。
    created: bool,
    /// 删掉了。
    deleted: bool,
    /// Agent 最近一次写完的内容；没能核实时停在之前的一次。
    text: Option<String>,
    /// `text` 里 Agent 写过的行，从 0 起，升序。
    lines: Vec<usize>,
    /// `text` 里 Agent 删掉过几行的地方：在第几行之前，升序。
    cuts: Vec<usize>,
    /// 是不是比较目录得来的，见 [`commands`]。
    guess: commands::Guess,
    /// 改名前的路径。
    from: Option<PathBuf>,
}

/// 改动记给哪一轮的哪个文件。
pub(in crate::app::agent) struct Edit<'a> {
    pub path: &'a Path,
    /// 这次改之前的内容。
    pub before: Option<&'a str>,
    /// 这次改完的内容，删掉了时为空；没能核实时为 `None`。
    pub after: Option<&'a str>,
    pub created: bool,
    pub deleted: bool,
}

/// `hunks` 之前的第 `line` 行现在在第几行；它改过、删掉了时为 `None`。
fn carry_line(hunks: &[LineHunk], line: usize) -> Option<usize> {
    let before = hunks.partition_point(|h| h.old.end <= line);
    if hunks.get(before).is_some_and(|h| h.old.start <= line) {
        return None;
    }
    Some(shift(hunks, before, line))
}

/// `hunks` 之前的第 `line` 行之前这个位置现在在哪里；两边的行改过时为 `None`。
fn carry_cut(hunks: &[LineHunk], line: usize) -> Option<usize> {
    let before = hunks.partition_point(|h| h.old.end < line);
    if hunks.get(before).is_some_and(|h| h.old.start <= line) {
        return None;
    }
    Some(shift(hunks, before, line))
}

/// 第 `line` 行在前 `count` 段改动之后挪到哪里。
fn shift(hunks: &[LineHunk], count: usize, line: usize) -> usize {
    match count.checked_sub(1).map(|i| &hunks[i]) {
        Some(last) => line - last.old.end + last.new.end,
        None => line,
    }
}

impl TurnFile {
    /// 写过的行和删过的地方在 `now` 里的位置。
    fn carried(&self, now: &str) -> (Vec<usize>, Vec<usize>) {
        let Some(text) = &self.text else {
            return Default::default();
        };
        let hunks = line_hunks(text, now);
        (
            (self.lines.iter())
                .filter_map(|&l| carry_line(&hunks, l))
                .collect(),
            (self.cuts.iter())
                .filter_map(|&l| carry_cut(&hunks, l))
                .collect(),
        )
    }

    /// Agent 把 `before` 改成了 `after`。
    fn write(&mut self, before: &str, after: &str) {
        // 两次写入之间用户改过的行先去掉。
        (self.lines, self.cuts) = self.carried(before);
        let hunks = line_hunks(before, after);
        let mut lines: Vec<usize> = (self.lines.iter())
            .filter_map(|&l| carry_line(&hunks, l))
            .chain(hunks.iter().flat_map(|h| h.new.clone()))
            .collect();
        let mut cuts: Vec<usize> = (self.cuts.iter())
            .filter_map(|&l| carry_cut(&hunks, l))
            .chain((hunks.iter()).filter_map(|h| h.new.is_empty().then_some(h.new.start)))
            .collect();
        // 改回了这一轮开始时的样子：没有改动。
        if self.original.as_deref() == Some(after) {
            lines.clear();
            cuts.clear();
        }
        lines.sort_unstable();
        lines.dedup();
        cuts.sort_unstable();
        cuts.dedup();
        (self.lines, self.cuts) = (lines, cuts);
        self.text = Some(after.to_owned());
    }

    /// 文件现在是 `now` 时各处 Agent 改动的行区间，升序；只删了几行的地方是空区间。
    fn marks(&self, now: &str) -> Vec<Range<usize>> {
        let (lines, cuts) = self.carried(now);
        let mut out: Vec<Range<usize>> = Vec::new();
        for line in lines {
            match out.last_mut() {
                Some(last) if last.end == line => last.end += 1,
                _ => out.push(line..line + 1),
            }
        }
        // 紧挨着写过的行的删除不另外标。
        let alone = |cut: &usize| !out.iter().any(|r| r.start <= *cut && *cut <= r.end);
        let cuts: Vec<usize> = cuts.into_iter().filter(alone).collect();
        out.extend(cuts.into_iter().map(|cut| cut..cut));
        out.sort_by_key(|r| (r.start, r.end));
        out
    }
}

impl Session {
    /// 记下这一轮里的一次改动；到了新的一轮时，上一轮的先清掉。
    pub(in crate::app::agent) fn record_turn_edit(&mut self, edit: &Edit<'_>) {
        let serial = self.flow.turn();
        let turn = &mut self.turn;
        if turn.serial != serial {
            turn.serial = serial;
            turn.files.clear();
        }
        turn.revision += 1;
        let at = (turn.files.iter()).position(|f| f.path == edit.path);
        let file = match at {
            Some(at) => &mut turn.files[at],
            None => {
                turn.files.push(TurnFile {
                    path: edit.path.to_path_buf(),
                    original: edit.before.map(str::to_owned),
                    created: edit.created,
                    deleted: false,
                    text: None,
                    lines: Vec::new(),
                    cuts: Vec::new(),
                    guess: Default::default(),
                    from: None,
                });
                let Some(last) = turn.files.last_mut() else {
                    return;
                };
                last
            }
        };
        file.deleted = edit.deleted;
        if let (Some(before), Some(after)) = (edit.before, edit.after) {
            file.write(before, after);
        }
    }

    /// 最近一次改过文件的那一轮改了几个文件。
    pub(crate) fn turn_files(&self) -> usize {
        self.turn.files.len()
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    fn file(original: &str) -> TurnFile {
        TurnFile {
            path: PathBuf::new(),
            original: Some(original.into()),
            created: false,
            deleted: false,
            text: None,
            lines: Vec::new(),
            cuts: Vec::new(),
            guess: Default::default(),
            from: None,
        }
    }

    #[test]
    fn marks_follow_the_text_and_leave_out_what_the_user_changed() {
        let mut f = file("a\nb\nc\nd\ne\n");
        f.write("a\nb\nc\nd\ne\n", "a\nB\nC\nd\ne\n");
        assert_eq!(f.marks("a\nB\nC\nd\ne\n"), [1..3]);
        // 用户在前面加了一行、又改了其中一行。
        assert_eq!(f.marks("new\na\nB\nmine\nd\ne\n"), [2..3]);
        // 用户改完以后 Agent 又改了最后一行：用户的那一行不算。
        f.write("a\nB\nmine\nd\ne\n", "a\nB\nmine\nd\nE\n");
        assert_eq!(f.marks("a\nB\nmine\nd\nE\n"), [1..2, 4..5]);
        // 换行符的写法不同不影响。
        assert_eq!(f.marks("a\r\nB\r\nmine\r\nd\r\nE\r\n"), [1..2, 4..5]);
    }

    #[test]
    fn deleted_lines_leave_a_mark_and_a_full_revert_leaves_none() {
        let mut f = file("a\nb\nc\n");
        f.write("a\nb\nc\n", "a\nc\n");
        assert_eq!(f.marks("a\nc\n"), [1..1]);
        assert_eq!(f.marks("x\na\nc\n"), [2..2]);
        // 用户在删掉的地方又写了东西。
        assert!(f.marks("a\nb\nc\n").is_empty());
        f.write("a\nc\n", "a\nb\nc\n");
        assert!(f.marks("a\nb\nc\n").is_empty());
    }
}
