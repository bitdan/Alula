//! 审查 Agent 的改动：在差异里选中代码，就地追问（见 [`side`]），或者写意见（见
//! [`comments`]）；看清这一轮改了什么（见 [`turn`]）。
//!
//! 选中的代码记成一段 [`Quote`]（文件、哪一侧、第几行、原文）；紧挨着选区弹出一行输入框
//! （[`ReviewInput`]），`Enter` 提交，焦点回到差异。绘制在 `crate::view::agent_review`。

pub(crate) mod comments;
mod side;
pub(crate) mod turn;

use std::path::PathBuf;

use cpui_render::Rect;
use winc_editor::DocumentId;
use winc_editor::diff_view::{DiffView, LEFT};
use winc_i18n::t;

use super::chat::CONTEXT_LIMIT;
use crate::app::agent::AgentFocus;
use crate::app::{App, Focus};
use crate::field::TextField;

/// 差异里的一段代码。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Quote {
    /// 文件的完整路径。
    pub path: PathBuf,
    /// 在改动前的一侧（否则在改动后的一侧）。
    pub old: bool,
    /// 这一侧的标题，例如「HEAD」「工作区」。
    pub side: String,
    /// 首末行，从 1 起。
    pub first: usize,
    pub last: usize,
    /// 选中的原文，最多 [`CONTEXT_LIMIT`] 个字符。
    pub text: String,
}

/// 输入框里写的是什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// 问题，发给追问会话。
    Ask,
    /// 意见；改已有的一条时是它的编号。
    Comment(Option<u64>),
}

/// 紧挨着选区的一行输入框。
#[derive(Debug)]
pub(crate) struct ReviewInput {
    pub purpose: Purpose,
    /// 说的是哪一段。
    pub quote: Quote,
    pub field: TextField,
    /// 在哪个标签里打开的：看别的标签时不显示。
    pub doc: DocumentId,
    /// 选中的最后一行下边的位置（窗口坐标）。
    pub anchor: (f32, f32),
}

/// 差异上能点的地方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReviewHit {
    /// 提交输入框里的字。
    Submit,
    /// 删掉正在改的意见。
    Delete,
    /// 把写好的意见发给 Agent。
    SendAll,
    /// 清空写好的意见。
    ClearAll,
}

/// 本窗口审查差异的状态。
#[derive(Debug, Default)]
pub(crate) struct Review {
    pub input: Option<ReviewInput>,
    /// 追问会话，见 [`side`]。
    side: side::SideLink,
    /// 写好还没发的意见，见 [`comments`]。
    comments: Vec<comments::Comment>,
    next_comment: u64,
    /// 各文档里本轮 Agent 改过的行，见 [`turn`]。
    turn_marks: turn::TurnMarks,
    /// 本轮改动的差异里各文件段头上的说明，见 [`turn::commands`]。
    turn_notes: std::collections::HashMap<PathBuf, String>,
    /// 上一帧画出的浮在差异上的卡片，和上面能点的地方。
    pub cards: Vec<Rect>,
    pub hits: Vec<(Rect, ReviewHit)>,
    /// 上一帧画出的意见标记，和这一帧正在收集的。
    pub marks: Vec<comments::Mark>,
    pub drawn_marks: Vec<comments::Mark>,
}

impl Quote {
    /// `lock.rs:12–30`。
    pub(crate) fn label(&self) -> String {
        let name = winc_editor::display_name(&self.path);
        if self.first == self.last {
            format!("{name}:{}", self.first)
        } else {
            format!("{name}:{}–{}", self.first, self.last)
        }
    }

    /// 哪一侧的说法：「改动前（HEAD）」。
    fn side_text(&self) -> String {
        if self.old {
            t!("agent-review-side-old", title = self.side.as_str())
        } else {
            t!("agent-review-side-new", title = self.side.as_str())
        }
    }
}

impl App {
    /// 当前标签是差异（或「未提交的更改」）。
    pub(crate) fn review_shown(&self) -> bool {
        self.combined_active() || self.editor.active().is_some_and(|d| d.diff.is_some())
    }

    /// 差异里选中的代码，和选区下边的位置；没有选中时取光标所在的一行。当前标签不是差异、差异里
    /// 没有光标时为 `None`。
    fn review_quote(&mut self) -> Option<(Quote, (f32, f32))> {
        self.in_active_diff(|app| app.diff_quote()).flatten()
    }

    fn diff_quote(&self) -> Option<(Quote, (f32, f32))> {
        let doc = self.editor.active()?;
        let view = doc.diff.as_deref()?;
        let (side, rope, range) = if let Some(side) = view.editing {
            let source = self.diff_editing_doc(view)?;
            let selection = source.selection;
            (
                side,
                source.text().rope()?,
                (selection.from(), selection.to()),
            )
        } else {
            let read = view.read_selection?;
            let (a, b) = read.range;
            (read.side, &view.side(read.side).text, (a.min(b), a.max(b)))
        };
        let len = rope.len_chars();
        let (mut from, mut to) = (range.0.min(len), range.1.min(len));
        let mut first = rope.char_to_line(from);
        let mut last = rope.char_to_line(to);
        if from == to {
            // 光标在文件末尾换行之后的空行上：那里没有代码，说的是前一行。
            if first > 0 && rope.line(first).len_chars() == 0 {
                first -= 1;
                last = first;
            }
            from = rope.line_to_char(first);
            to = from + rope.line(first).len_chars();
        } else if last > first && rope.line_to_char(last) == to {
            // 整行选中时终点在下一行的行首：那一行不算。
            last -= 1;
        }
        let text = (rope.slice(from..to.min(from + CONTEXT_LIMIT)).to_string())
            .trim_end_matches(['\r', '\n'])
            .to_owned();
        let quote = Quote {
            path: self.diff_full_path(view)?,
            old: side == LEFT,
            side: view.side(side).title.clone(),
            first: first + 1,
            last: last + 1,
            text,
        };
        Some((quote, self.diff_line_bottom(view, side, last)))
    }

    /// 差异 `view` 所说的文件的完整路径；差异里的路径可能是相对于仓库的。
    fn diff_full_path(&self, view: &DiffView) -> Option<PathBuf> {
        let path = view.file_path()?;
        Some(match (self.git.root.as_deref()).or(self.editor.root()) {
            Some(root) => root.join(path),
            None => path.to_path_buf(),
        })
    }

    /// 第 `side` 侧第 `line` 行的下边画在哪里：（文字的左边，下边），限制在差异的正文里。
    fn diff_line_bottom(&self, view: &DiffView, side: usize, line: usize) -> (f32, f32) {
        let parts = self.diff_parts(view);
        let body = parts.body;
        let lh = self.fonts.line_height;
        let pos = (self.editor.active()).map_or(0.0, |d| d.scroll_line.max(0.0));
        let row = view.row_of(side, line) as f64;
        let map = view.unified_map();
        let below = if view.is_unified() {
            map.pos_of(side, row) - pos
        } else if view.aligned {
            map.aligned_pos(side, row) - pos
        } else {
            row - view.side_scroll(side, pos, f64::from(body.h / lh))
        };
        let y = body.y + (below as f32 + 1.0) * lh;
        (parts.panes[side].text.x, y.min(body.bottom()).max(body.y))
    }

    /// 打开说 `quote` 的输入框。
    fn open_review_input(&mut self, purpose: Purpose, quote: Quote, anchor: (f32, f32)) {
        let Some(doc) = self.editor.active().map(|d| d.id) else {
            return;
        };
        self.ime.field_preedit.clear();
        self.agent.review.input = Some(ReviewInput {
            purpose,
            quote,
            field: TextField::multiline(),
            doc,
            anchor,
        });
        self.set_focus(Focus::Agent(AgentFocus::Review));
        self.reset_blink();
        self.request_redraw();
    }

    /// 输入框正在显示（在它打开的那个标签里）。
    pub(crate) fn review_input_shown(&self) -> bool {
        let active = self.editor.active().map(|d| d.id);
        (self.agent.review.input.as_ref()).is_some_and(|input| Some(input.doc) == active)
    }

    /// 关掉输入框，焦点回到差异。
    fn close_review_input(&mut self) {
        self.agent.review.input = None;
        self.ime.field_preedit.clear();
        if self.focus == Focus::Agent(AgentFocus::Review) {
            self.set_focus(Focus::Editor);
        }
        self.request_redraw();
    }

    /// 提交输入框里的字；空着时什么也不做。
    fn submit_review_input(&mut self) {
        let Some(input) = &self.agent.review.input else {
            return;
        };
        let text = input.field.text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        let (purpose, quote) = (input.purpose, input.quote.clone());
        self.close_review_input();
        match purpose {
            Purpose::Ask => self.ask_side(&text, &quote),
            Purpose::Comment(id) => self.save_comment(id, quote, text),
        }
    }

    /// 输入框里的按键：`Enter` 提交，`Shift+Enter` 换行，`Esc` 关掉。
    pub(in crate::app) fn on_key_review_input(
        &mut self,
        event: &winit::event::KeyEvent,
        base: &str,
        cmd: bool,
    ) {
        use winit::keyboard::{Key, NamedKey};
        let shift = self.pointer.modifiers.shift_key();
        match &event.logical_key {
            Key::Named(NamedKey::Enter) if shift => {
                self.edit_field(|f| f.insert("\n"));
            }
            Key::Named(NamedKey::Enter) => self.submit_review_input(),
            Key::Named(key @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) if !cmd => {
                let down = *key == NamedKey::ArrowDown;
                if let Some(input) = &mut self.agent.review.input {
                    input.field.move_vertical(down, shift);
                }
                self.reset_blink();
            }
            Key::Named(NamedKey::Escape) => self.close_review_input(),
            _ => self.on_key_field(event, base, cmd),
        }
        self.request_redraw();
    }

    /// 输入框和焦点对不上时改好：没写字、没改过就离开的关掉，写了字的留着，点一下接着写。
    pub(in crate::app) fn settle_review_input(&mut self) {
        let focused = self.focus == Focus::Agent(AgentFocus::Review);
        let review = &self.agent.review;
        let untouched = |input: &ReviewInput| {
            let was = match input.purpose {
                Purpose::Comment(Some(id)) => review.comment(id).map(|c| c.note.as_str()),
                _ => None,
            };
            input.field.text().trim() == was.unwrap_or_default()
        };
        match &review.input {
            Some(input) if !focused && untouched(input) => {
                self.agent.review.input = None;
                self.request_redraw();
            }
            Some(_) if focused && !self.review_input_shown() => self.focus = Focus::Editor,
            None if focused => self.focus = Focus::Editor,
            _ => {}
        }
    }

    /// (`x`, `y`) 在浮在差异上的卡片、意见的标记上：下面的部件不响应。
    pub(in crate::app) fn over_review_card(&self, x: f32, y: f32) -> bool {
        (self.agent.review.cards.iter()).any(|card| card.contains(x, y))
            || self.review_mark_at(x, y).is_some()
    }

    /// (`x`, `y`) 处的意见标记；只算当前标签里的，点其他窗格先切过去。
    fn review_mark_at(&self, x: f32, y: f32) -> Option<(Rect, u64)> {
        let active = self.editor.active()?.id;
        (self.agent.review.marks.iter())
            .find(|(rect, _, doc)| *doc == active && rect.contains(x, y))
            .map(|&(rect, id, _)| (rect, id))
    }

    /// 在浮在差异上的卡片、意见的标记上按下。
    pub(in crate::app) fn press_review_card(&mut self, x: f32, y: f32) {
        let hit = (self.agent.review.hits.iter())
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| *hit);
        match hit {
            Some(ReviewHit::Submit) => self.submit_review_input(),
            Some(ReviewHit::Delete) => {
                let input = self.agent.review.input.as_ref();
                if let Some(Purpose::Comment(Some(id))) = input.map(|input| input.purpose) {
                    self.agent.review.remove_comment(id);
                }
                self.close_review_input();
            }
            Some(ReviewHit::SendAll) => self.send_comments(),
            Some(ReviewHit::ClearAll) => self.ask_clear_comments(),
            None if self.field_at(x, y) == Some(Focus::Agent(AgentFocus::Review)) => {
                self.set_focus(Focus::Agent(AgentFocus::Review));
                self.click_field(x, y);
            }
            None if (self.agent.review.cards.iter()).any(|card| card.contains(x, y)) => {}
            None => {
                if let Some((mark, id)) = self.review_mark_at(x, y) {
                    self.edit_comment(id, mark);
                }
            }
        }
        self.request_redraw();
    }
}

// 测试里 `[1..2]` 说的就是只有一处的行区间。
#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests;
