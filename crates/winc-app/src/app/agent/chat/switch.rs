//! 几段会话之间换来换去：「＋」新开一段，在侧栏的「会话」视图里点一段换过去（见 `tasks::list`）。
//! 换下来的会话停放到 `AgentHub` 接着跑，草稿跟着会话走（见 `hub`）。
//!
//! 分叉另起一段，原编号只用于读历史，见同级模块 fork。
//! 点只有记录的会话时另起一段续上它，对话由 Agent 从它自己的会话文件里读回来。

use std::path::{Path, PathBuf};

use alula_agent::chat::Backend;

use super::{Restore, Session};
use crate::app::agent::hub::AgentHub;

mod ui;

impl Session {
    /// 是窗口刚打开、还什么都没做的一段：没说过话、没在干活，也没续上什么。
    fn untouched(&self) -> bool {
        self.entries.is_empty()
            && self.incoming.is_none()
            && !self.active()
            && self.record_id().is_none()
            && self.pending_fork().is_none()
    }

    /// 另起一段来续上 `record`：设置用这一段的，还没有进程，目录和模型列表由调用方填。
    pub(in crate::app::agent) fn resuming(&self, record: &super::Record) -> Self {
        let mut next = self.fresh();
        if next.backend != record.backend {
            next.backend = record.backend;
            next.models.clear();
        }
        next.restore_links(record);
        next.restore_mode(record);
        next.task = record.task.clone();
        next.restore = Restore::Id(record.session.clone());
        next.name = record.name.clone();
        // 列表里显示的可能是名字，不当成第一个问题。
        let title = Some(record.title.clone());
        next.saved_title = title.filter(|t| !t.is_empty() && next.name.as_ref() != Some(t));
        next
    }

    /// 另起一段来续上列表里的 `record`，在目录 `dir`；还没有进程。
    fn opening(&self, record: &super::Record, dir: PathBuf) -> Self {
        // 列表画出来以后可能改过名字、撤销过设备，以文件里现在的为准。
        let now = super::saved::current(record);
        let mut next = self.resuming(&super::Record {
            title: record.title.clone(),
            ..now
        });
        if next.models.is_empty() {
            next.load_cached_models();
        }
        next.dir = dir;
        next
    }

    /// 它在 Agent 那边的会话编号，选了历史会话、还没启动 Agent 时也有。
    pub(in crate::app::agent) fn record_id(&self) -> Option<&str> {
        let restoring = match &self.restore {
            Restore::Id(id) => Some(id.as_str()),
            _ => None,
        };
        self.known_session().or(restoring)
    }
}

impl AgentHub {
    /// 取走目录 `dir` 里开着的一段 `backend` 的会话；不取执行者的。
    fn take_opened(&mut self, dir: &Path, backend: Backend) -> Option<Session> {
        let found = (self.in_dir(dir))
            .find(|s| s.backend == backend && s.links.worker.is_none())
            .map(|s| s.id);
        found.and_then(|id| self.take_id(id))
    }

    /// 取走目录 `dir` 里开着的、`backend` 的会话 `id`。
    fn take_record(&mut self, dir: &Path, backend: Backend, id: &str) -> Option<Session> {
        let found = (self.in_dir(dir))
            .find(|s| s.backend == backend && s.record_id() == Some(id))
            .map(|s| s.id);
        found.and_then(|found| self.take_id(found))
    }
}

#[cfg(test)]
mod tests;
