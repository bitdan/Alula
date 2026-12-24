//! 窗口这一侧：换目录时换会话、关窗口时停放、退出前的确认。

use crate::app::agent::chat::Session;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::time::Instant;

use winc_i18n::t;

use super::AgentHub;
use crate::app::agent::{AgentEvent, chat, phone, tasks, tray};
use crate::app::{App, CloseRequest, UserEvent};

/// 各窗口共用的 [`AgentHub`]，连同只属于桌面的手机远程和托盘。
#[derive(Debug, Default)]
pub(crate) struct DeskHub {
    hub: AgentHub,
    /// 手机远程的状态，见 [`phone`]。
    pub(crate) phone: phone::Phone,
    /// 窗口里点了、要由应用一层做的手机远程的事。
    pub(crate) phone_actions: Vec<phone::PhoneAction>,
    /// 托盘图标，见 [`tray`]。
    pub(crate) tray: tray::Tray,
}

impl Deref for DeskHub {
    type Target = AgentHub;

    fn deref(&self) -> &AgentHub {
        &self.hub
    }
}

impl DerefMut for DeskHub {
    fn deref_mut(&mut self) -> &mut AgentHub {
        &mut self.hub
    }
}

/// 窗口上一次按哪个目录选的会话。
#[derive(Debug, Default)]
pub(crate) struct Place {
    /// 选过了；窗口刚建好、关掉以后为假。
    chosen: bool,
    root: Option<PathBuf>,
}

impl App {
    /// 窗口打开的目录变了时，换成那个目录的会话：原来的停放起来接着跑，停放着的接回来，没有时
    /// 另起一段。每帧和显示面板前调用，没变时什么也不做。
    pub(in crate::app) fn sync_agent_folder(&mut self) {
        self.choose_agent_folder(false);
    }

    /// 为分叉开的窗口不先接回原会话，否则会意外清掉未读标记。
    pub(in crate::app::agent) fn sync_fork_folder(&mut self) {
        self.choose_agent_folder(true);
    }

    fn choose_agent_folder(&mut self, fork: bool) {
        let first = !self.agent.place.chosen;
        if !first && self.editor.root() == self.agent.place.root.as_deref() {
            return;
        }
        if !first {
            self.reset_session_page();
        }
        // 追问跟着差异走，换了目录就没有意义了。
        self.drop_side_session();
        self.agent.place = Place {
            chosen: true,
            root: self.editor.root().map(Path::to_path_buf),
        };
        let dir = self.agent_cwd();
        let fork = fork || self.link.shared.agents.borrow().actions.iter().any(|action| {
            matches!(action, tasks::TaskAction::Fork { source, .. } if winc_editor::same_folder(&dir, &source.dir))
        });
        let parked = if fork {
            None
        } else {
            self.link.shared.agents.borrow_mut().take(&dir)
        };
        if first && parked.is_none() {
            self.agent.chat.dir = dir;
            return;
        }
        let mut next = parked.unwrap_or_else(|| self.agent.chat.fresh());
        next.dir = dir;
        self.show_agent_session(next);
        if !fork && self.agent_chat_shown() {
            self.load_agent_saved();
            self.warm_agent_chat();
        }
        self.request_redraw();
    }

    /// 面板换成显示 `next`，原来的停放起来。
    pub(in crate::app::agent) fn show_agent_session(&mut self, next: Session) {
        let old = self.swap_agent_session(next);
        self.link.shared.agents.borrow_mut().park(old);
    }

    /// 面板换成显示 `next`，返回原来的，它的草稿跟着它。
    pub(in crate::app::agent) fn swap_agent_session(&mut self, mut next: Session) -> Session {
        if !next.side
            && let Some(id) = next.record_id()
        {
            chat::saved::opened(next.backend, id);
        }
        let draft = self.agent.view.replace_draft(next.draft.take());
        let mut old = std::mem::replace(&mut self.agent.chat, next);
        old.draft = draft;
        // 等着接对话的空会话不等了，也就没有值得留下的。
        let waiting = old.incoming.is_some();
        // 换 Agent 的读取和总结只属于原窗口：离开视野就作废，结果到达时只提示、不写不切。
        if let Some(note) = old.cancel_carry(t!("agent-chat-carry-stale-session")) {
            self.flash(note);
        }
        if waiting {
            old.entries.clear();
        }
        old
    }

    /// 窗口要关了（应用不退出）：会话停放起来，Agent 接着干活。
    pub(in crate::app) fn leave_agent_session(&mut self) {
        self.note_left();
        self.drop_side_session();
        let active = self.agent.chat.active();
        let fresh = self.agent.chat.fresh();
        self.show_agent_session(fresh);
        self.agent.place = Place::default();
        self.agent.view.open = false;
        self.agent.view.in_panel = false;
        if active {
            self.link.shared.agents.borrow_mut().left = true;
        }
    }

    /// 窗口里的会话没做完。
    pub(crate) fn agent_active(&self) -> bool {
        self.agent.chat.active()
    }

    /// 结束本窗口会话的进程，对话留着。
    pub(crate) fn stop_agent_session(&mut self) {
        self.agent.chat.release();
    }

    /// 聊天标签关着、会话又闲够久时结束进程，见 [`Session::rest`]。
    pub(crate) fn rest_agent(&mut self, now: Instant) -> Option<Instant> {
        let watched = self.agent.view.open;
        let before = self.agent.chat.entries.len();
        let wake = self.agent.chat.rest(now, watched);
        // 到点自动发出了「继续」。
        if self.agent.chat.entries.len() != before {
            self.request_redraw();
        }
        wake
    }

    /// 退出会中断几段没做完的会话；已经问过时为 0。
    pub(super) fn agents_to_interrupt(&self) -> usize {
        let hub = self.link.shared.agents.borrow();
        if hub.quitting { 0 } else { hub.active() }
    }

    /// 退出前还有 Agent 没做完时先确认，整个应用只问一次。已经弹出确认框时返回真，回答后由
    /// [`App::agent_quit_confirmed`] 继续。
    pub(in crate::app) fn confirm_agent_quit(&mut self) -> bool {
        if self.closing.confirming.is_some() {
            return true;
        }
        let count = self.agents_to_interrupt();
        if count == 0 || self.window.handle.is_none() {
            return false;
        }
        self.show_window();
        let shown = self.show_confirm(
            &t!("agent-chat-quit-confirm", count = count),
            t!("agent-chat-quit-confirm-detail"),
            t!("cmd-quit"),
            |ok| Some(UserEvent::Agent(AgentEvent::Quit(ok))),
        );
        // 没有弹出时与取消相同（见 `App::confirm_terminal_quit`）。
        if shown {
            self.closing.confirming = Some(CloseRequest::Quit);
        }
        true
    }

    /// [`App::confirm_agent_quit`] 的回答：同意时接着问终端里的程序，再退出。
    pub(in crate::app) fn agent_quit_confirmed(&mut self, ok: bool) {
        if self.closing.confirming.take().is_none() {
            return;
        }
        if !ok {
            crate::app::lifecycle::closing::quit_abandoned();
        } else if !self.confirm_terminal_quit(CloseRequest::Quit) {
            self.request_close(CloseRequest::Quit);
        }
    }
}
