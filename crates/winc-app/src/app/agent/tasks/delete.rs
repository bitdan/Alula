//! 删除一段会话，三个入口（两种右键菜单和「⋯」）都走这里，每次都先确认。
//!
//! Codex 有正式的删除接口，用它永久删除；Claude、Antigravity 没有，只从列表移除，不碰它们的
//! 数据目录，确认框里照实说明。Codex 的在后台删，成功后才去掉记录，失败时列表不变。
//!
//! 和归档（只是收起来）、移除工作树（见 `menu`）是两回事：工作树和分支一律保留。

use alula_agent::chat::Backend;
use winc_i18n::t;

use super::{TaskRow, TaskState};
use crate::app::agent::chat::{Session, saved};
use crate::app::agent::hub::AgentHub;

mod ui;

/// 要删除的会话。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteTarget {
    /// 开着时是它的编号。
    pub(in crate::app::agent) id: Option<u64>,
    pub(in crate::app::agent) backend: Backend,
    /// Agent 的会话编号；还没有时对话只在内存里。
    pub(in crate::app::agent) session: Option<String>,
}

impl From<&TaskRow> for DeleteTarget {
    fn from(row: &TaskRow) -> Self {
        Self {
            id: Some(row.id),
            backend: row.backend,
            session: row.session.clone(),
        }
    }
}

impl DeleteTarget {
    fn is(&self, session: &Session) -> bool {
        self.id == Some(session.id)
            || (self.session.is_some()
                && self.backend == session.backend
                && self.session.as_deref() == session.record_id())
    }
}

impl Session {
    /// 没在回答、等答复、准备或收尾，可以删除。追问关掉就没了，不用删。
    pub(in crate::app::agent) fn can_delete(&self) -> bool {
        !self.side
            && !self.active()
            && !self.links.unfinished
            && self.task_state() != TaskState::Preparing
            && !(self.links.worker.as_ref()).is_some_and(|w| w.cleanup.is_some())
    }
}

impl AgentHub {
    pub(in crate::app::agent) fn deleting(&self, backend: Backend, id: &str) -> bool {
        self.deleting.iter().any(|(b, s)| *b == backend && s == id)
    }

    /// Codex 的 `id` 删完了：成功时去掉记录，失败时列表保持原样。
    pub(crate) fn deleted(&mut self, backend: Backend, id: &str, ok: bool) {
        self.deleting.retain(|(b, s)| !(*b == backend && s == id));
        if ok {
            saved::forget(backend, id);
            self.removed_links.push((backend, id.to_owned()));
        }
    }
}

/// 后台启动 Agent 改它的会话没成的原因。
pub(in crate::app::agent) fn change_error(backend: Backend, error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::NotFound => crate::app::agent::oneshot::start_error(backend, error),
        std::io::ErrorKind::TimedOut => t!("agent-oneshot-timeout", agent = backend.name()),
        _ => error.to_string(),
    }
}

#[cfg(test)]
#[path = "delete/tests.rs"]
mod tests;
