//! 编辑区里的标记、在改动之间跳，和「查看本轮改动」的标签。

use crate::app::agent::chat::Session;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;

use winc_core::Lines;
use winc_editor::DocumentId;
use winc_editor::diff_view::{DiffSide, DiffView};
use winc_i18n::t;

use super::TurnFile;
use crate::app::git::combined::{TurnSection, TurnSource};
use crate::app::{App, Focus};

/// 超过这么多字节的文件不标行（取自调参）：每次编辑都要重新比较一遍。
const MARK_LIMIT: usize = 2 * 1024 * 1024;

/// 一个文档里的标记：按什么算的（会话、轮次里的第几次改动、文档的版本），和各处的行区间。
type Marks = ((u64, u64, u64), Vec<Range<usize>>);

/// 各文档里 Agent 改过的行。
#[derive(Debug, Default)]
pub(crate) struct TurnMarks {
    docs: HashMap<DocumentId, Marks>,
    /// 各文件作为文档路径的写法：换算要访问磁盘，每个文件只算一次。
    paths: HashMap<PathBuf, PathBuf>,
    /// 标出的行可能是命令改的那些文档。
    pub(super) guessed: HashSet<DocumentId>,
}

impl App {
    /// 文档 `id` 里本轮 Agent 改过的行。
    pub(crate) fn agent_line_marks(&self, id: DocumentId) -> &[Range<usize>] {
        (self.agent.review.turn_marks.docs.get(&id)).map_or(&[], |(_, marks)| marks)
    }

    /// 在窗口的主会话上运行 `f`：面板显示追问时，它停放着。
    fn with_main_session<T>(&self, f: impl FnOnce(&Session) -> T) -> Option<T> {
        if !self.agent.chat.get().side {
            return Some(f(&self.agent.chat.get()));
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
