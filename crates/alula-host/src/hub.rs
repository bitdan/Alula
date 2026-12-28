//! 开着的 Agent 会话，都归这里，整个进程一份。
//!
//! 一段会话同一时刻只在一处：有窗口在看时在那个窗口的座位上（见 [`Seat`]），窗口关掉、换到别的
//! 目录时连同输入到一半的草稿停放起来（[`AgentHub::park`]），Agent 接着干活；再有窗口打开那个
//! 目录时取回去（[`AgentHub::take`]）。同一个目录只会开在一个窗口里，不会有两个窗口要同一段。
//!
//! 一个目录可以有几段会话：窗口一次只看一段，在会话列表里换到别的一段、或点「＋」新开一段时，
//! 原来那段也停放起来（见 `chat::switch`），按编号取回（[`AgentHub::take_id`]）。
//!
//! 停放期间照样收事件、记改动、发出排队的消息，只是没有界面。Agent 来了新事件时
//! `AgentEvent::Session` 带着会话的编号，由 `winc_app::winc` 交给现在的主人。

use std::path::Path;
use std::time::{Duration, Instant};

use alula_agent::chat::Backend;
use winc_i18n::t;

use super::chat::lead::Consent;
use super::chat::{Effect, Session};

mod shown;

pub use shown::Seat;

/// 会话闲着、又没有窗口在看时，过这么久结束 Agent 的进程（每个约占 250 MB）。对话留着，再提问时
/// 续上。还有后台任务在跑时不算闲着，跑完了从那时算起。
pub const IDLE: Duration = Duration::from_secs(10 * 60);

/// 要告诉用户的话有多要紧；怎么显示由界面决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    /// 说明情况，不需要处理。
    Info,
    /// 操作完成。
    Done,
    /// 需要用户注意或处理，但操作没有失败。
    Warning,
    /// 操作失败。
    Error,
}

/// 要告诉用户的一句话。核心只把它送出来，在哪里、怎么显示由外壳决定。
pub type Notice = (NoticeKind, String);

/// 开着的会话，连同各窗口合起来的一点情况。只在界面线程上用。
#[derive(Debug, Default)]
pub struct AgentHub {
    /// 本机定时任务。
    pub schedule: crate::schedule::Schedule,
    /// 排着的并入。
    pub integrations: Vec<Integration>,
    /// 刚去掉记录的会话：和它有关的指挥关系要解除。
    pub removed_links: Vec<(Backend, String)>,
    /// 正在后台永久删除的会话，见 `tasks::delete`：删完以前不能打开。
    pub deleting: Vec<(Backend, String)>,
    /// 等着同步给 Agent 的名字和归档，见 `sync`。
    pub syncs: super::sync::Queue,
    /// 上次自动归档检查的时刻和当时设置的闲置天数，各窗口共用。
    pub archive_check: Option<(std::time::Instant, u16)>,
    /// 会话开过的 PR 什么时候查过，见 `pulls`。
    pub pull_checks: super::pulls::check::Checks,
    /// 各窗口正在看的会话。
    shown: shown::Shown,
    /// 停放的会话，最近停放的在末尾。
    pub parked: Vec<Session>,
    /// 各窗口正在看的会话里有几段没做完；每处理完一个事件刷新一次。
    in_windows: usize,
    /// 正在逐个请各窗口退出：要不要中断 Agent 已经问过。
    pub quitting: bool,
    /// 刚关掉的窗口留下了没做完的会话，还没告诉用户。
    pub left: bool,
    /// 各处会话的汇总，见 `tasks`。
    pub overview: super::tasks::Overview,
    /// 窗口在总览里点了、要交给会话的主人做的事。
    pub actions: Vec<super::tasks::TaskAction>,
    /// 等着被移除的工作树任务，见 `tasks::menu`。
    pub removing: Vec<super::tasks::Removing>,
    /// 手机远程的状态，见 [`crate::phone`]。
    pub phone: super::phone::Phone,
    /// 用户在电脑上点了、还没做的手机远程的事。
    pub phone_actions: Vec<super::phone::PhoneAction>,
}

/// 排队等待执行的并入请求。
#[derive(Debug)]
pub struct Integration {
    /// 要并入的会话。
    pub id: u64,
    /// 只重试清理，不再并入。
    pub cleanup: bool,
    /// 用户确认过的冲突文件。
    pub consent: Option<Consent>,
}

impl AgentHub {
    /// 停放 `session`；空白的不留。
    pub fn park(&mut self, session: Session) {
        if !session.is_blank() {
            self.parked.push(session);
        }
    }

    /// 停放 `session`，空白的也留着：马上要按编号取回。
    pub fn hold(&mut self, session: Session) {
        self.parked.push(session);
    }

    /// 取走目录 `dir` 的会话，有几段时取最近停放的；不取追问。
    pub fn take(&mut self, dir: &Path) -> Option<Session> {
        let at = (self.parked.iter()).rposition(|s| {
            !s.side && s.links.worker.is_none() && winc_editor::same_folder(&s.dir, dir)
        })?;
        Some(self.parked.remove(at))
    }

    /// 有等着在目录 `dir` 里做的分叉。
    pub fn forking_in(&self, dir: &Path) -> bool {
        self.actions.iter().any(|action| {
            matches!(action, super::tasks::TaskAction::Fork { source, .. }
                if winc_editor::same_folder(dir, &source.dir))
        })
    }

    /// 座位是 `seat` 的窗口打开了目录 `dir`：返回要换成的一段，原来看着的由窗口停放起来。停放着的接
    /// 回来，没有时另起一段。`fresh` 时不接回来（要在这里分叉）；`first` 是窗口第一次选，没有能接回来
    /// 的就接着用原来的，返回 `None`。
    pub fn enter_folder(
        &mut self,
        dir: &Path,
        seat: &Seat,
        first: bool,
        fresh: bool,
    ) -> Option<Session> {
        let parked = match fresh {
            true => None,
            false => self.take(dir),
        };
        if first && parked.is_none() {
            return None;
        }
        let mut next = parked.unwrap_or_else(|| self.seated(seat).fresh());
        next.dir = dir.to_path_buf();
        Some(next)
    }

    /// 停放着的会话。
    pub fn parked(&self) -> impl Iterator<Item = &Session> {
        self.parked.iter()
    }

    /// 停放着的会话，可以改。
    pub fn parked_mut(&mut self) -> impl Iterator<Item = &mut Session> {
        self.parked.iter_mut()
    }

    /// 取走编号是 `id` 的会话。
    pub fn take_id(&mut self, id: u64) -> Option<Session> {
        let at = self.parked.iter().position(|s| s.id == id)?;
        Some(self.parked.remove(at))
    }

    /// 停放着的、目录是 `dir` 的会话，最近停放的在前；不含追问。
    pub fn in_dir<'a>(&'a self, dir: &'a Path) -> impl Iterator<Item = &'a Session> {
        (self.parked.iter().rev()).filter(move |s| !s.side && winc_editor::same_folder(&s.dir, dir))
    }

    /// 除了 `except`，开着的会话里有续上了 `backend` 的会话 `id` 的，或正要续上它的。
    pub(crate) fn has_agent_session(&self, backend: Backend, id: &str, except: u64) -> bool {
        (self.open()).any(|s| s.id != except && s.backend == backend && s.record_id() == Some(id))
    }

    /// 停放着的会话 `id` 来了事件：处理它们，返回要告诉用户的话；不在这里时为 `None`。
    pub fn poll(&mut self, id: u64) -> Option<Option<Notice>> {
        let session = self.parked.iter_mut().find(|s| s.id == id)?;
        Some(session.poll_parked(&mut self.removed_links))
    }

    /// 有几段会话没做完（在回答、等用户处理，或有后台任务在跑），包括各窗口里的。
    pub fn active(&self) -> usize {
        self.in_windows + self.parked_active()
    }

    fn parked_active(&self) -> usize {
        self.parked.iter().filter(|s| s.has_work()).count()
    }

    /// 刷新各窗口里没做完的会话数。
    pub fn set_in_windows(&mut self, count: usize) {
        self.in_windows = count;
    }

    /// 开始或取消逐个请各窗口退出。
    pub fn set_quitting(&mut self, quitting: bool) {
        self.quitting = quitting;
    }

    /// 刚关掉的窗口留下了没做完的会话时，说现在有几段在后台；只说一次。
    pub fn take_left(&mut self) -> Option<Notice> {
        let left = std::mem::take(&mut self.left);
        let count = Some(self.parked_active()).filter(|count| left && *count > 0)?;
        Some((NoticeKind::Info, t!("agent-chat-left", count = count)))
    }

    /// 结束闲得够久的会话的进程，返回下一次要看的时刻。
    pub fn rest(&mut self, now: Instant) -> Option<Instant> {
        (self.parked.iter_mut())
            .filter_map(|s| s.rest(now, false))
            .min()
    }

    /// 结束全部停放的会话的进程，对话留着。
    pub fn stop_all(&mut self) {
        for session in &mut self.parked {
            session.release();
        }
    }
}

impl Session {
    /// 没做完：在回答、在准备工作树，或等用户答复。
    pub fn active(&self) -> bool {
        self.integrating()
            || self.worker_running()
            || self.busy()
            || self.asking()
            || self.prep.as_ref().is_some_and(|p| p.working())
    }

    /// 在等用户答复审批或问题。
    pub fn asking(&self) -> bool {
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
    fn poll_parked(&mut self, removed: &mut Vec<(Backend, String)>) -> Option<Notice> {
        let before = self.task_state();
        let mut warning = None;
        if let super::tasks::Prepared::Failed(prompt) = self.poll_prep()
            && self.draft.is_none()
        {
            // 建工作树失败：问题留作草稿，接回窗口时在输入框里。
            let (draft, _) = self.draft.get_or_insert_default();
            draft.set_text(&prompt);
        }
        self.settle_pictures();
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
    pub fn rest(&mut self, now: Instant, watched: bool) -> Option<Instant> {
        if let Some(until) = self.worker_exit_deadline(now) {
            return Some(until);
        }
        // 等着额度重置后自动继续：进程留着，到点发「继续」（见 `chat::resume`）。
        if let Some(wake) = self.auto_resume_tick(now) {
            self.idle_since = None;
            return wake;
        }
        if watched || self.links.unfinished || self.chat.is_none() || self.has_work() {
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

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
#[cfg(test)]
mod tests;
