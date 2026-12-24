//! 会话列表的右键菜单里「换 Agent 继续」：不用先打开那段会话，直接换到另一个 Agent，或者存成交接
//! 文件给 Alula 以外的 Agent 读。
//!
//! 原会话只读：记录、归档和未读标记都不动，开着的也不停。换过去时先开一段目标 Agent 的空会话，
//! 权限当场收紧（规则同 `handoff`），再在后台读原来的对话；读好了写成新会话续上，或者把摘要放进
//! 输入框。等的时候不能发消息；离开或取消就什么都不写。
//!
//! 换到别的目录的会话走分叉的那条路（[`TaskAction::Fork`](crate::tasks::TaskAction)），
//! 由开着那个目录的窗口来做。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use alula_agent::carry::{Carried, Item};
use alula_agent::chat::{Access, Backend, Capability};
use winc_i18n::t;

use super::fork::Source;
use super::handoff::{carry_read_error, write_carried};
use super::saved::{self, Saved};
use super::summary::{Written, request_summary};
use super::{EntryKind, Record, Restore, Session};
use crate::AgentSettings;
use crate::hub::AgentHub;
use crate::oneshot::OneShot;
use crate::tasks::TaskRow;

/// 「换 Agent 继续」里的一项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    /// 带上完整历史。
    Full(Backend),
    /// 只带摘要。
    Summary(Backend),
    /// 存成交接文件，见 `handoff_file`。
    File,
}

impl Pass {
    /// 菜单里的字。
    pub fn label(self) -> &'static str {
        match self {
            Pass::Full(Backend::Claude) => t!("agent-pass-full-claude"),
            Pass::Full(Backend::Codex) => t!("agent-pass-full-codex"),
            Pass::Summary(Backend::Claude) => t!("agent-pass-summary-claude"),
            Pass::Summary(Backend::Codex) => t!("agent-pass-summary-codex"),
            // 不能换进 Antigravity。
            Pass::Full(Backend::Antigravity) | Pass::Summary(Backend::Antigravity) => "",
            Pass::File => t!("agent-handoff-file"),
        }
    }

    /// 换成要交给目标窗口的；存成文件时为 `None`。`before` 是原会话实际生效的权限，`writer` 说换到
    /// 一家时由谁写摘要。
    pub fn order(
        self,
        before: Option<Access>,
        writer: impl Fn(Backend) -> Backend,
    ) -> Option<Order> {
        let (to, writer) = match self {
            Pass::Full(to) => (to, None),
            Pass::Summary(to) => (to, Some(writer(to))),
            Pass::File => return None,
        };
        Some(Order { to, writer, before })
    }
}

/// `backend` 的会话能换到哪几家。
pub fn targets(backend: Backend) -> impl Iterator<Item = Backend> {
    (Backend::ALL.into_iter())
        .filter(move |to| *to != backend && to.supports(Capability::CarryTarget))
}

/// 跟着 [`Source`](super::fork::Source) 交给目标窗口的：怎么换。
#[derive(Debug, Clone, PartialEq)]
pub struct Order {
    /// 换到哪个 Agent。
    pub to: Backend,
    /// 摘要由谁写；带完整历史时为 `None`。
    pub writer: Option<Backend>,
    /// 原会话实际生效的权限；不知道时为 `None`。
    pub before: Option<Access>,
}

/// 正等着接过来的对话：记在新开的那段会话上。会话的 `summing` 放掉后台就停下。
#[derive(Debug)]
pub struct Incoming {
    /// 原来的 Agent。
    pub from: Backend,
    /// 原会话在 Agent 那边的编号。
    pub source: String,
    /// 原会话的标题。
    pub title: String,
    /// 怎么换。
    pub order: Order,
    /// 权限和平时选的不一样时要说的话。
    pub note: Option<String>,
}

/// 后台做完了。编号是新开的那段会话的。
#[derive(Debug)]
pub enum Passed {
    /// 原来的对话读出来了。
    Read(u64, Result<Vec<Item>, String>),
    /// 摘要写好了；取消时错误为 `None`。
    Summary(u64, Result<Written, Option<String>>),
    /// 交接文件写好了。
    File(Result<PathBuf, String>),
}

/// 接过来的对话不能用了。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotReceived {
    /// 已经离开或取消，那时已经说过了。
    Left,
    /// 没读成或没写成，原因写进了对话。
    Failed,
}

/// 在后台读原来的对话，见 [`PassJob::run`]。
#[derive(Debug)]
pub struct PassJob {
    chat: u64,
    from: Backend,
    source: String,
    dir: PathBuf,
    program: Option<PathBuf>,
    /// 请谁写摘要；带完整历史时为 `None`。
    writers: Option<Vec<(Backend, OneShot)>>,
    /// 会话放掉它就是不要了。
    watch: Weak<()>,
}

impl PassJob {
    /// 读出对话，要摘要时接着请 Agent 写，要放在后台线程上。结果按编号交给那段会话的
    /// [`Session::receive_read`] 或 [`Session::receive_written`]。
    pub fn run(&self) -> Passed {
        let items = read(self.from, &self.source, &self.dir, self.program.as_deref());
        let cancelled = || self.watch.strong_count() == 0;
        match &self.writers {
            None => Passed::Read(self.chat, items),
            Some(writers) => {
                Passed::Summary(self.chat, summary(items, self.from, writers, cancelled))
            }
        }
    }
}

/// 把 `backend` 在目录 `dir` 的会话 `id` 存成交接文件，要放在后台线程上；返回文件的路径。
///
/// # Errors
///
/// 读不出对话或写不了文件时返回原因。
pub fn save_file(
    backend: Backend,
    id: &str,
    dir: &Path,
    title: &str,
    program: Option<&Path>,
) -> Result<PathBuf, String> {
    let items = read(backend, id, dir, program)?;
    super::handoff_file::save(backend, id, dir, title, items)
}

/// 读出 `from` 的会话 `id`，要放在后台线程上。
///
/// # Errors
///
/// 读不出对话时返回原因。
pub fn read(
    from: Backend,
    id: &str,
    dir: &Path,
    program: Option<&Path>,
) -> Result<Vec<Item>, String> {
    if from == Backend::Antigravity {
        alula_agent::sessions::conversation(id, dir, program).map_err(|e| carry_read_error(&e))
    } else {
        alula_agent::carry::read(from, id, dir)
    }
}

impl TaskRow {
    /// 能「换 Agent 继续」：没在回答、等答复、准备、并入或正在读取。`here` 是窗口正在看的会话，它正等着
    /// 接的那段也不能。
    pub fn can_pass(&self, here: Option<&Session>) -> bool {
        self.can_fork()
            && !self.carrying
            && !self.integrating
            && !(self.worker.as_ref()).is_some_and(|w| w.running || w.cleanup.is_some())
            && !(self.session.as_ref())
                .is_some_and(|id| here.is_some_and(|s| s.receives(self.backend, id)))
    }
}

impl AgentHub {
    /// 只有记录的会话 `r` 能「换 Agent 继续」；`here` 见 [`TaskRow::can_pass`]。
    pub fn can_pass_record(&self, r: &Record, here: Option<&Session>) -> bool {
        // 列表画出来以后可能已经在别处打开了。
        let live = (self.overview().sessions.iter()).find(|row| row.matches(r));
        !r.pending_cleanup()
            && !r.worker.as_ref().is_some_and(|w| w.running)
            && live.is_none_or(|row| row.can_pass(here))
            && !here.is_some_and(|s| s.receives(r.backend, &r.session))
    }
}

impl Session {
    /// 正等着把 `backend` 的会话 `id` 接过来。
    fn receives(&self, backend: Backend, id: &str) -> bool {
        (self.incoming.as_ref()).is_some_and(|i| i.from == backend && i.source == id)
    }

    /// 另起一段目标 Agent 的空会话，等着按 `order` 接 `source` 的对话；返回它和要在后台做的。权限当场
    /// 收紧，读好以前不启动、不发消息。
    pub fn receiving(
        &self,
        source: Source,
        order: Order,
        settings: &AgentSettings,
    ) -> (Self, PassJob) {
        let mut next = self.fresh();
        next.backend = order.to;
        next.models.clear();
        next.load_cached_models();
        next.restore = Restore::Nothing;
        next.dir.clone_from(&source.dir);
        next.task = source.task;
        next.saved_title = Some(source.title.clone()).filter(|t| !t.trim().is_empty());
        let note = next.limit_mode(order.before);
        let alive = Arc::new(());
        let job = PassJob {
            chat: next.id,
            from: source.backend,
            source: source.id.clone(),
            dir: source.dir,
            program: settings.program(source.backend),
            writers: (order.writer)
                .map(|by| next.summary_writers_with(|by| settings.program(by), by, order.to)),
            watch: Arc::downgrade(&alive),
        };
        next.summing = Some(alive);
        next.incoming = Some(Box::new(Incoming {
            from: source.backend,
            source: source.id,
            title: source.title,
            order,
            note,
        }));
        (next, job)
    }

    /// 原来的对话读出来了：写成目标 Agent 在目录 `cwd` 的新会话。返回等着的是哪段，和写好的，接着用
    /// [`Session::enter_carried`] 续上。
    ///
    /// # Errors
    ///
    /// 不等了，或者没读成、没写成。
    pub fn receive_read(
        &mut self,
        items: Result<Vec<Item>, String>,
        cwd: &Path,
    ) -> Result<(Incoming, Carried), NotReceived> {
        let incoming = self.take_incoming().ok_or(NotReceived::Left)?;
        let written = items.and_then(|items| write_carried(&items, cwd, incoming.order.to));
        match written {
            Ok(carried) => Ok((incoming, carried)),
            Err(error) => {
                let text = t!("agent-chat-carry-failed", error = error);
                self.push(EntryKind::Error, text);
                Err(NotReceived::Failed)
            }
        }
    }

    /// 摘要写好了：显示在对话里。返回原来的 Agent 和摘要，随第一个问题发出（[`Written::context`]）。
    ///
    /// # Errors
    ///
    /// 不等了，或者没写成。
    pub fn receive_written(
        &mut self,
        written: Result<Written, Option<String>>,
    ) -> Result<(Backend, Written), NotReceived> {
        let incoming = self.take_incoming().ok_or(NotReceived::Left)?;
        match written {
            Ok(written) => {
                self.name.clone_from(&self.saved_title);
                self.receive_summary(incoming.from, &written, incoming.note);
                Ok((incoming.from, written))
            }
            Err(error) => {
                let error = error.unwrap_or_default();
                self.push(
                    EntryKind::Error,
                    t!("agent-pass-summary-failed", error = error),
                );
                Err(NotReceived::Failed)
            }
        }
    }

    /// 取下等着的；已经离开或取消时为 `None`。
    fn take_incoming(&mut self) -> Option<Incoming> {
        let incoming = self.incoming.take()?;
        self.summing = None;
        Some(*incoming)
    }

    /// 输入框上方那一行：正在等哪段对话。
    pub(super) fn incoming_progress(&self) -> Option<String> {
        let order = &self.incoming.as_ref()?.order;
        Some(match order.writer {
            Some(by) => t!("agent-chat-summary-running", agent = by.name()),
            None => t!("agent-chat-carry-reading", agent = order.to.name()),
        })
    }

    /// 不等了：后台停下，返回要说的话。
    pub(super) fn cancel_incoming(&mut self, reason: &str) -> Option<String> {
        let incoming = self.incoming.take()?;
        self.summing = None;
        let note = match incoming.order.writer {
            Some(_) => t!("agent-chat-summary-cancelled", reason = reason),
            None => t!("agent-chat-carry-failed", error = reason),
        };
        self.push(EntryKind::Note, note.clone());
        Some(note)
    }
}

/// 没有额度信息时由谁写摘要。
pub fn usual_writer(from: Backend, to: Backend) -> Backend {
    let source = Session {
        backend: from,
        ..Session::default()
    };
    source.summary_writer(to)
}

/// 续上记录 `r` 时会生效的权限，和它最近一轮用的里更严的那个；都不知道时为 `None`。
pub fn record_access(r: &Record) -> Option<Access> {
    // 列表画出来以后可能撤销过设备，以文件里现在的为准。
    let now = saved::current(r);
    let last = now.settings.as_ref().and_then(|s| s.mode.clone());
    let mut resumed = Session::default();
    resumed.apply_saved(&Saved::load());
    resumed.backend = now.backend;
    resumed.restore_mode(&now);
    resumed.agent_mode.clone_from(&last);
    let resumed = resumed.access();
    match last.and_then(|mode| now.backend.access(&mode)) {
        Some(last) => Some(resumed.map_or(last, |access| access.min(last))),
        None => resumed,
    }
}

/// 请 `writers` 总结读出来的对话。
///
/// # Errors
///
/// 没写成时返回原因，取消时为 `None`。
pub fn summary(
    items: Result<Vec<Item>, String>,
    from: Backend,
    writers: &[(Backend, OneShot)],
    cancelled: impl Fn() -> bool,
) -> Result<Written, Option<String>> {
    request_summary(items.map_err(Some)?, from, writers, cancelled)
}
