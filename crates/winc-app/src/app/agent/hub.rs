//! 没有窗口在看的 Agent 会话，归整个进程管。
//!
//! 会话同一时刻只有一个主人：窗口在看时是那个窗口（`App::agent` 的 `chat`），窗口关掉、换到别的
//! 目录时连同输入到一半的草稿停放到这里（[`AgentHub::park`]），Agent 接着干活；再有窗口打开那个
//! 目录时接回去（[`AgentHub::take`]）。同一个目录只会开在一个窗口里，不会有两个窗口要同一段。
//!
//! 一个目录可以有几段会话：窗口一次只看一段，在会话列表里换到别的一段、或点「＋」新开一段时，
//! 原来那段也停放到这里（见 `chat::switch`），按编号取回（[`AgentHub::take_id`]）。
//!
//! 停放期间照样收事件、记改动、发出排队的消息，只是没有界面。Agent 来了新事件时
//! [`AgentEvent::Session`] 带着会话的编号，由 `crate::winc` 交给现在的主人。

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use alula_agent::chat::Backend;
use winc_i18n::t;

use super::chat::lead::Consent;
use super::chat::{Effect, Session};
use crate::app::agent::AgentEvent;
pub(crate) use crate::app::lifecycle::notice::NoticeKind;
use crate::app::{App, CloseRequest, UserEvent};

/// 会话闲着、又没有窗口在看时，过这么久结束 Agent 的进程（每个约占 250 MB）。对话留着，再提问时
/// 续上。不马上结束：Claude 可能还有后台命令，跑完会自己接着说。
const IDLE: Duration = Duration::from_secs(10 * 60);

/// 停放的会话，连同各窗口合起来的一点情况。只在界面线程上用。
#[derive(Debug, Default)]
pub(crate) struct AgentHub {
    pub(crate) integrations: Vec<Integration>,
    /// 手机远程的状态，见 [`super::phone`]。
    pub(crate) phone: super::phone::Phone,
    /// 托盘图标，见 [`super::tray`]。
    pub(crate) tray: super::tray::Tray,
    pub(in crate::app::agent) removed_links: Vec<(Backend, String)>,
    /// 正在后台永久删除的会话，见 `tasks::delete`：删完以前不能打开。
    pub(super) deleting: Vec<(Backend, String)>,
    /// 等着同步给 Agent 的名字和归档，见 `sync`。
    pub(super) syncs: super::sync::Queue,
    /// 上次自动归档检查的时刻和当时设置的闲置天数，各窗口共用。
    pub(super) archive_check: Option<(std::time::Instant, u16)>,
    pub(super) parked: Vec<Session>,
    /// 各窗口正在看的会话里有几段没做完；每处理完一个事件刷新一次。
    in_windows: usize,
    /// 正在逐个请各窗口退出：要不要中断 Agent 已经问过。
    pub(super) quitting: bool,
    /// 刚关掉的窗口留下了没做完的会话，还没告诉用户。
    left: bool,
    /// 各处会话的汇总，见 `tasks`。
    pub(super) overview: super::tasks::Overview,
    /// 窗口在总览里点了、要交给会话的主人做的事。
    pub(super) actions: Vec<super::tasks::TaskAction>,
    /// 等着被移除的工作树任务，见 `tasks::menu`。
    pub(super) removing: Vec<super::tasks::Removing>,
}

/// 排队等待执行的并入请求。
#[derive(Debug)]
pub(crate) struct Integration {
    pub id: u64,
    pub cleanup: bool,
    pub consent: Option<Consent>,
}

impl AgentHub {
    /// 停放 `session`；空白的不留。
    pub(crate) fn park(&mut self, session: Session) {
        if !session.is_blank() {
            self.parked.push(session);
        }
    }

    /// 停放 `session`，空白的也留着：马上要按编号取回。
    pub(super) fn hold(&mut self, session: Session) {
        self.parked.push(session);
    }

    /// 取走目录 `dir` 的会话，有几段时取最近停放的；不取追问。
    pub(crate) fn take(&mut self, dir: &Path) -> Option<Session> {
        let at = (self.parked.iter()).rposition(|s| {
            !s.side && s.links.worker.is_none() && winc_editor::same_folder(&s.dir, dir)
        })?;
        Some(self.parked.remove(at))
    }

    /// 停放着的会话。
    pub(crate) fn parked(&self) -> impl Iterator<Item = &Session> {
        self.parked.iter()
    }

    pub(crate) fn parked_mut(&mut self) -> impl Iterator<Item = &mut Session> {
        self.parked.iter_mut()
    }

    /// 取走编号是 `id` 的会话。
    pub(crate) fn take_id(&mut self, id: u64) -> Option<Session> {
        let at = self.parked.iter().position(|s| s.id == id)?;
        Some(self.parked.remove(at))
    }

    /// 停放着的、目录是 `dir` 的会话，最近停放的在前；不含追问。
    pub(crate) fn in_dir<'a>(&'a self, dir: &'a Path) -> impl Iterator<Item = &'a Session> {
        (self.parked.iter().rev()).filter(move |s| !s.side && winc_editor::same_folder(&s.dir, dir))
    }

    /// 停放着的会话里有续上了 `backend` 的会话 `id` 的。
    pub(crate) fn has_agent_session(&self, backend: Backend, id: &str) -> bool {
        (self.parked.iter()).any(|s| s.backend == backend && s.session.as_deref() == Some(id))
    }

    /// 停放着的会话 `id` 来了事件：处理它们，返回要告诉用户的话；不在这里时为 `None`。
    pub(crate) fn poll(&mut self, id: u64) -> Option<Option<(NoticeKind, String)>> {
        let session = self.parked.iter_mut().find(|s| s.id == id)?;
        Some(session.poll_parked(&mut self.removed_links))
    }

    /// 有几段会话没做完（在回答，或等用户处理），包括各窗口里的。
    pub(crate) fn active(&self) -> usize {
        self.in_windows + self.parked_active()
    }

    fn parked_active(&self) -> usize {
        self.parked.iter().filter(|s| s.active()).count()
    }

    /// 刷新各窗口里没做完的会话数。
    pub(crate) fn set_in_windows(&mut self, count: usize) {
        self.in_windows = count;
    }

    /// 开始或取消逐个请各窗口退出。
    pub(crate) fn set_quitting(&mut self, quitting: bool) {
        self.quitting = quitting;
    }

    /// 刚关掉的窗口留下了没做完的会话时，返回现在有几段在后台；只返回一次。
    pub(crate) fn take_left(&mut self) -> Option<usize> {
        let left = std::mem::take(&mut self.left);
        Some(self.parked_active()).filter(|count| left && *count > 0)
    }

    /// 结束闲得够久的会话的进程，返回下一次要看的时刻。
    pub(crate) fn rest(&mut self, now: Instant) -> Option<Instant> {
        (self.parked.iter_mut())
            .filter_map(|s| s.rest(now, false))
            .min()
    }

    /// 结束全部停放的会话的进程，对话留着。
    pub(crate) fn stop_all(&mut self) {
        for session in &mut self.parked {
            session.release();
        }
    }
}

impl Session {
    /// 没做完：在回答、在准备工作树，或等用户答复。
    pub(crate) fn active(&self) -> bool {
        self.integrating()
            || self.worker_running()
            || self.busy()
            || self.asking()
            || self.prep.as_ref().is_some_and(|p| p.working())
    }

    /// 在等用户答复审批或问题。
    pub(crate) fn asking(&self) -> bool {
        !self.approvals.is_empty() || !self.questions.is_empty()
    }

    /// 没有值得留下的东西。
    fn is_blank(&self) -> bool {
        self.entries.is_empty()
            && self.draft.is_none()
            && !self.active()
            && self.pending_fork().is_none()
            && self.record_id().is_none()
    }

    /// 没有窗口时处理 Agent 送来的事件。返回要告诉用户的话：开始等答复了，或者做完了。
    fn poll_parked(
        &mut self,
        removed: &mut Vec<(Backend, String)>,
    ) -> Option<(NoticeKind, String)> {
        let before = self.task_state();
        let mut warning = None;
        if let super::tasks::Prepared::Failed(prompt) = self.poll_prep()
            && self.draft.is_none()
        {
            // 建工作树失败：问题留作草稿，接回窗口时在输入框里。
            let mut input = crate::field::TextField::multiline();
            input.set_text(&prompt);
            self.draft = Some((input, Vec::new()));
        }
        for event in self.received() {
            for effect in self.apply(event) {
                // 其余的都是给界面的：接回窗口时整个重画。
                match effect {
                    Effect::Remember(old) => super::chat::remember(self, old.as_deref()),
                    Effect::Forget(backend, id) => {
                        super::chat::forget(backend, &id);
                        removed.push((backend, id));
                    }
                    Effect::PutBack(question) => self.put_back(&question),
                    Effect::Warn(message) => warning = Some((NoticeKind::Warning, message)),
                    _ => {}
                }
            }
            if self.chat.is_none() {
                break;
            }
        }
        self.take_command_edits();
        self.send_waiting();
        self.news_since(before).or(warning)
    }

    /// 闲着又没有窗口在看（`watched`）满 [`IDLE`] 时结束进程；还没满时返回到点的时刻。
    pub(crate) fn rest(&mut self, now: Instant, watched: bool) -> Option<Instant> {
        if let Some(until) = self.worker_exit_deadline(now) {
            return Some(until);
        }
        // 等着额度重置后自动继续：进程留着，到点发「继续」（见 `chat::resume`）。
        if let Some(wake) = self.auto_resume_tick(now) {
            self.idle_since = None;
            return wake;
        }
        if watched || self.links.unfinished || self.chat.is_none() || self.active() {
            self.idle_since = None;
            return None;
        }
        let until = *self.idle_since.get_or_insert(now) + IDLE;
        if now < until {
            return Some(until);
        }
        self.idle_since = None;
        self.stop();
        None
    }
}

/// 窗口上一次按哪个目录选的会话。
#[derive(Debug, Default)]
pub(super) struct Place {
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
    pub(super) fn sync_fork_folder(&mut self) {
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
            matches!(action, super::tasks::TaskAction::Fork { source, .. } if winc_editor::same_folder(&dir, &source.dir))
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
    pub(super) fn swap_agent_session(&mut self, mut next: Session) -> Session {
        if !next.side
            && let Some(id) = next.record_id()
        {
            super::chat::saved::opened(next.backend, id);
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
    fn agents_to_interrupt(&self) -> usize {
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

#[cfg(test)]
pub(super) mod tests;
