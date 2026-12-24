//! 这一轮改了什么：最近一次改过文件的那一轮里，各文件最初的内容、Agent 写过的行。
//!
//! 「查看本轮改动」把各文件在这一轮开始时和现在的内容依次排在合并差异标签里
//! （`crate::app::git::combined`）；编辑区行号栏左边的细条标出 Agent 写过的行，「上一处 / 下一处
//! Agent 改动」在它们之间跳，可以跨文件。和 Git 的改动标记各算各的。
//!
//! Agent 写过的行跟着文字走：记下它最近一次写完的内容和其中写过的行，文字再变时逐行对过去，用户
//! 后来改过的行对不上，就不再算 Agent 的。

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use winc_core::Lines;
use winc_core::diff::{LineHunk, line_hunks};
use winc_editor::DocumentId;
use winc_editor::diff_view::{DiffSide, DiffView};
use winc_i18n::t;

use crate::app::agent::chat::Session;
use crate::app::git::combined::{TurnSection, TurnSource};
use crate::app::{App, Focus};

pub(in crate::app::agent) mod commands;

/// 超过这么多字节的文件不标行（取自调参）：每次编辑都要重新比较一遍。
const MARK_LIMIT: usize = 2 * 1024 * 1024;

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

/// 一个文档里的标记：按什么算的（会话、轮次里的第几次改动、文档的版本），和各处的行区间。
type Marks = ((u64, u64, u64), Vec<Range<usize>>);

/// 各文档里 Agent 改过的行。
#[derive(Debug, Default)]
pub(super) struct TurnMarks {
    docs: HashMap<DocumentId, Marks>,
    /// 各文件作为文档路径的写法：换算要访问磁盘，每个文件只算一次。
    paths: HashMap<PathBuf, PathBuf>,
    /// 标出的行可能是命令改的那些文档。
    guessed: HashSet<DocumentId>,
}

impl App {
    /// 文档 `id` 里本轮 Agent 改过的行。
    pub(crate) fn agent_line_marks(&self, id: DocumentId) -> &[Range<usize>] {
        (self.agent.review.turn_marks.docs.get(&id)).map_or(&[], |(_, marks)| marks)
    }

    /// 在窗口的主会话上运行 `f`：面板显示追问时，它停放着。
    fn with_main_session<T>(&self, f: impl FnOnce(&Session) -> T) -> Option<T> {
        if !self.agent.chat.side {
            return Some(f(&self.agent.chat));
        }
        let hub = self.link.shared.agents.borrow();
        self.agent.review.parked_main(&hub).map(f)
    }

    /// 每帧绘制之前：文档的文字、这一轮的改动变了时重算标记。
    pub(in crate::app::agent) fn update_turn_marks(&mut self) {
        let mut old = std::mem::take(&mut self.agent.review.turn_marks);
        let marks = self.with_main_session(|chat| {
            let mut marks = TurnMarks::default();
            for file in &chat.turn.files {
                let path = (old.paths.remove(&file.path))
                    .unwrap_or_else(|| self.editor.document_path(&file.path));
                let docs = self.editor.documents.iter();
                for doc in docs.filter(|d| d.path.as_ref() == Some(&path)) {
                    let Some(rope) = doc.text().rope() else {
                        continue;
                    };
                    if rope.len_bytes() > MARK_LIMIT || doc.is_pending() {
                        continue;
                    }
                    let key = (chat.id, chat.turn.revision, doc.revision);
                    let kept = old.docs.remove(&doc.id).filter(|(was, _)| *was == key);
                    let entry = kept.unwrap_or_else(|| (key, file.marks(&rope.to_string())));
                    marks.docs.insert(doc.id, entry);
                    if file.guess != Default::default() {
                        marks.guessed.insert(doc.id);
                    }
                }
                marks.paths.insert(file.path.clone(), path);
            }
            marks
        });
        self.agent.review.turn_marks = marks.unwrap_or_default();
    }

    /// 「上一处 / 下一处 Agent 改动」：先在当前文件里找，没有了接着到本轮改过的上一个、下一个
    /// 文件。
    pub(in crate::app) fn step_agent_change(&mut self, forward: bool) {
        self.update_turn_marks();
        let mut here = None;
        if let Some(doc) = self.editor.active().filter(|d| d.diff.is_none()) {
            here.clone_from(&doc.path);
            let caret = doc.text().line_of(doc.selection.head);
            let marks = self.agent_line_marks(doc.id).iter();
            let line = if forward {
                marks.map(|r| r.start).find(|&l| l > caret)
            } else {
                marks.rev().map(|r| r.start).find(|&l| l < caret)
            };
            if let Some(line) = line {
                self.go_to_agent_change(line);
                return;
            }
        }
        let files: Vec<PathBuf> = self
            .with_main_session(|chat| {
                (chat.turn.files.iter())
                    .filter(|f| !f.deleted && !(f.lines.is_empty() && f.cuts.is_empty()))
                    .map(|f| self.editor.document_path(&f.path))
                    .collect()
            })
            .unwrap_or_default();
        if files.is_empty() {
            self.flash(t!("agent-turn-none"));
            return;
        }
        let at = files.iter().position(|f| Some(f) == here.as_ref());
        let next = match (at, forward) {
            (Some(at), true) => files.get(at + 1),
            (Some(at), false) => at.checked_sub(1).and_then(|i| files.get(i)),
            (None, true) => files.first(),
            (None, false) => files.last(),
        };
        let Some(next) = next.cloned() else {
            self.flash(if forward {
                t!("agent-turn-no-next")
            } else {
                t!("agent-turn-no-previous")
            });
            return;
        };
        self.open_path_then(&next, move |app| {
            app.update_turn_marks();
            let Some(id) = app.editor.active().map(|d| d.id) else {
                return;
            };
            let marks = app.agent_line_marks(id);
            let mark = if forward { marks.first() } else { marks.last() };
            if let Some(line) = mark.map(|r| r.start) {
                app.go_to_agent_change(line);
            }
        });
    }

    fn go_to_agent_change(&mut self, line: usize) {
        if let Some(doc) = self.editor.active() {
            let text = doc.text();
            let pos = text.line_start(line.min(text.line_count().saturating_sub(1)));
            self.select(pos, pos);
            self.set_focus(Focus::Editor);
        }
    }

    /// 「查看本轮改动」：各文件在这一轮开始时和现在的内容，依次排在合并差异标签里。
    pub(in crate::app) fn open_agent_turn(&mut self) {
        self.note_turn_files();
        let Some((source, sections)) = self.turn_sections() else {
            self.flash(t!("agent-turn-none"));
            return;
        };
        self.open_turn_changes(source, sections);
    }

    /// 本轮改动的标签开着时，Agent 又改了文件就跟上。
    pub(in crate::app::agent) fn refresh_agent_turn(&mut self) {
        let Some(shown) = self.combined_turn() else {
            return;
        };
        let now = self.with_main_session(|chat| (chat.id, chat.turn.revision));
        if now.is_some_and(|(id, revision)| id == shown.session && revision != shown.revision)
            && let Some((source, sections)) = self.turn_sections()
        {
            self.note_turn_files();
            self.update_turn_changes(source, sections);
        }
    }

    /// 记下各段段头上的说明。
    fn note_turn_files(&mut self) {
        let notes = self.with_main_session(|chat| {
            (chat.turn.files.iter())
                .filter_map(|f| Some((self.editor.document_path(&f.path), f.note()?)))
                .collect()
        });
        self.agent.review.turn_notes = notes.unwrap_or_default();
    }

    /// 本轮改过的各文件的差异；这段会话还没改过文件时为 `None`。
    fn turn_sections(&self) -> Option<(TurnSource, Vec<TurnSection>)> {
        self.with_main_session(|chat| {
            if chat.turn.files.is_empty() {
                return None;
            }
            let source = TurnSource {
                session: chat.id,
                revision: chat.turn.revision,
            };
            let sections = (chat.turn.files.iter()).map(|f| self.turn_section(f));
            Some((source, sections.collect()))
        })?
    }

    fn turn_section(&self, file: &TurnFile) -> TurnSection {
        let path = &self.editor.document_path(&file.path);
        let name = winc_editor::display_name(path).into_owned();
        let language = winc_syntax::detect(&name);
        let view = file.original.as_ref().map(|original| {
            let open = (self.editor.documents.iter())
                .find(|d| d.path.as_ref() == Some(path) && d.holds_file_text());
            let now = match file.deleted {
                true => String::new(),
                false => self.agent_current_text(path),
            };
            let old = DiffSide::new(t!("agent-turn-side-before"), original, None, language);
            let target = (!file.deleted).then(|| path.clone());
            let new = DiffSide::new(t!("agent-turn-side-now"), &now, target, language);
            let mut view = DiffView::new_with(old, new, self.editor.diff_indent_heuristic);
            view.source = open.map(|d| d.revision).filter(|_| !file.deleted);
            if file.deleted {
                view.snapshot_path = Some(path.clone());
            }
            view
        });
        TurnSection {
            path: path.clone(),
            created: file.created,
            deleted: file.deleted,
            view: view.ok_or_else(|| t!("agent-chat-no-original", name = name.as_str())),
        }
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
