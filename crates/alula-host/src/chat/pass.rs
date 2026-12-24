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

use alula_agent::carry::Item;
use alula_agent::chat::{Access, Backend, Capability};
use winc_i18n::t;

use super::handoff::carry_read_error;
use super::saved::{self, Saved};
use super::summary::{Written, request_summary};
use super::{EntryKind, Record, Session};
use crate::oneshot::OneShot;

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

impl Session {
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
