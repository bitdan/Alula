//! 差异批注：在差异里选中几行写意见，写完一次发给主会话。
//!
//! 意见只在内存里，按窗口打开的目录分开；行号旁边有一个小标记，点它能改、能删。发送时合成一条
//! 消息，逐条写明文件、行号、原文和意见；写完以后文件又变了的标上「位置可能变了」。还有没发的
//! 意见时，关窗口前提醒一次。

use std::path::PathBuf;

use alula_agent::chat::Input;
use cpui_render::Rect;
use winc_editor::DocumentId;
use winc_editor::diff_view::{DiffView, LEFT, RIGHT};
use winc_i18n::t;

use super::{Purpose, Quote};
use crate::app::agent::AgentEvent;
use crate::app::lifecycle::closing::{CloseRequest, quit_abandoned};
use crate::app::{App, UserEvent};

/// 一条意见。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Comment {
    id: u64,
    /// 写的时候窗口打开的目录。
    root: Option<PathBuf>,
    pub quote: Quote,
    pub note: String,
}

/// 行号旁边的标记：（位置，意见的编号，所在的标签）。
pub(crate) type Mark = (Rect, u64, DocumentId);

impl App {
    /// 「写意见」：在差异里选中的代码旁边打开输入框。
    pub(in crate::app) fn comment_on_diff(&mut self) {
        if !self.agent_wanted() {
            self.flash(t!("agent-chat-disabled"));
            return;
        }
        match self.review_quote() {
            Some((quote, anchor)) => {
                self.open_review_input(Purpose::Comment(None), quote, anchor);
            }
            None => self.flash(t!("agent-review-nothing")),
        }
    }

    /// 现在打开的目录里写的意见。
    pub(crate) fn review_comments(&self) -> impl Iterator<Item = &Comment> {
        let root = self.editor.root();
        (self.agent.review.comments.iter()).filter(move |c| c.root.as_deref() == root)
    }

    /// 差异 `view` 里要画标记的各行：（哪一侧，从 0 起的行号，意见的编号）。标记画在最后一行。
    pub(crate) fn diff_comment_lines(&self, view: &DiffView) -> Vec<(usize, usize, u64)> {
        // 没有意见时（绝大多数的帧）不拼路径。
        if self.agent.review.comments.is_empty() {
            return Vec::new();
        }
        let Some(path) = self.diff_full_path(view) else {
            return Vec::new();
        };
        self.review_comments()
            .filter(|c| c.quote.path == path)
            .filter_map(|c| {
                let side = if c.quote.old { LEFT } else { RIGHT };
                (view.side(side).title == c.quote.side).then_some((side, c.quote.last - 1, c.id))
            })
            .collect()
    }

    /// 写好了一条意见：`id` 是正在改的那一条。
    pub(super) fn save_comment(&mut self, id: Option<u64>, quote: Quote, note: String) {
        let review = &mut self.agent.review;
        if let Some(old) = (review.comments.iter_mut()).find(|c| Some(c.id) == id) {
            old.note = note;
            return;
        }
        review.next_comment += 1;
        review.comments.push(Comment {
            id: review.next_comment,
            root: self.editor.root().map(std::path::Path::to_path_buf),
            quote,
            note,
        });
    }

    /// 打开第 `id` 条意见来改；标记画在 `mark`。
    pub(super) fn edit_comment(&mut self, id: u64, mark: Rect) {
        let Some(comment) = self.agent.review.comment(id).cloned() else {
            return;
        };
        let anchor = (mark.x, mark.bottom());
        self.open_review_input(Purpose::Comment(Some(id)), comment.quote, anchor);
        if let Some(input) = &mut self.agent.review.input {
            input.field.set_text(&comment.note);
        }
    }

    /// 把写好的意见合成一条消息发给主会话；没法启动 Agent 时意见留着。
    pub(super) fn send_comments(&mut self) {
        self.sync_agent_folder();
        self.load_agent_saved();
        self.leave_side_session();
        let chat = self.agent.chat.get();
        let ready = chat.chat.is_some() || chat.prep.is_some();
        drop(chat);
        if !ready && !self.start_agent_chat(None) {
            return;
        }
        self.queue_comments();
        self.flush_agent_queue();
        self.reveal_agent_panel();
        self.request_redraw();
    }

    /// 把意见排进主会话的队列并清掉。
    pub(super) fn queue_comments(&mut self) {
        let comments: Vec<Comment> = self.review_comments().cloned().collect();
        if comments.is_empty() {
            return;
        }
        let mut message = t!("agent-comments-prompt", count = comments.len());
        let mut shown = t!("agent-comments-count", count = comments.len());
        shown.push('\n');
        for (i, comment) in comments.iter().enumerate() {
            let quote = &comment.quote;
            let moved = match self.comment_moved(quote) {
                true => t!("agent-comments-moved"),
                false => "",
            };
            message.push_str("\n\n");
            message.push_str(&t!(
                "agent-comments-item",
                index = i + 1,
                path = self.agent_display_path(&quote.path),
                side = quote.side_text(),
                first = quote.first,
                last = quote.last,
                moved = moved,
                code = quote.text.as_str(),
                note = comment.note.as_str()
            ));
            shown.push_str(&format!("\n{}. {} {}", i + 1, quote.label(), comment.note));
        }
        let mut chat = self.agent.chat.get_mut();
        chat.flow.enqueue(shown, vec![Input::Text(message)]);
        chat.flow.deliver();
        drop(chat);
        self.agent.view.follow = true;
        self.drop_folder_comments();
    }

    /// 写完以后文件又变了：原来的几行里已经不是选中的原文。改动前的一侧是固定的版本，不会变。
    fn comment_moved(&self, quote: &Quote) -> bool {
        if quote.old {
            return false;
        }
        let now = self.agent_current_text(&quote.path);
        let lines: Vec<&str> = (now.lines())
            .skip(quote.first - 1)
            .take(quote.last + 1 - quote.first)
            .collect();
        !(lines.join("\n")).contains(&quote.text.replace('\r', ""))
    }

    fn drop_folder_comments(&mut self) {
        let root = self.editor.root().map(std::path::Path::to_path_buf);
        (self.agent.review.comments).retain(|c| c.root != root);
    }

    /// 「清空」：确认后丢掉这个目录里写的意见。
    pub(super) fn ask_clear_comments(&mut self) {
        let count = self.review_comments().count();
        self.show_confirm(
            &t!("agent-comments-clear-confirm", count = count),
            "",
            t!("agent-comments-clear"),
            |ok| Some(UserEvent::Agent(AgentEvent::ReviewDiscard(ok))),
        );
    }

    /// 关窗口、退出前还有没发的意见时提醒。已经弹出确认框时返回真，回答后由
    /// [`App::review_discard_answered`] 继续 `request`。
    pub(in crate::app) fn confirm_unsent_comments(&mut self, request: CloseRequest) -> bool {
        if self.closing.confirming.is_some() {
            return true;
        }
        let count = self.agent.review.comments.len();
        if count == 0 || self.window.handle.is_none() {
            return false;
        }
        self.show_window();
        let shown = self.show_confirm(
            &t!("agent-comments-close-confirm", count = count),
            t!("agent-comments-close-detail"),
            t!("agent-comments-discard"),
            |ok| Some(UserEvent::Agent(AgentEvent::ReviewDiscard(ok))),
        );
        // 没有弹出时与取消相同（见 `App::confirm_terminal_quit`）。
        if shown {
            self.closing.confirming = Some(request);
        }
        true
    }

    /// 要不要丢掉意见的回答：在关窗口、退出时问的，同意后接着关。
    pub(in crate::app) fn review_discard_answered(&mut self, ok: bool) {
        match (self.closing.confirming.take(), ok) {
            (Some(CloseRequest::Quit), false) => quit_abandoned(),
            (_, false) => {}
            (None, true) => self.drop_folder_comments(),
            (Some(request), true) => {
                self.agent.review.comments.clear();
                if request == CloseRequest::Quit {
                    self.request_quit();
                } else {
                    self.close_window_confirmed();
                }
            }
        }
        self.request_redraw();
    }
}

impl super::Review {
    pub(super) fn comment(&self, id: u64) -> Option<&Comment> {
        self.comments.iter().find(|c| c.id == id)
    }

    pub(super) fn remove_comment(&mut self, id: u64) {
        self.comments.retain(|c| c.id != id);
    }
}
