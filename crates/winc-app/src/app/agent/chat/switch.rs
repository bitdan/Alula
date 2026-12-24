//! 几段会话之间换来换去：「＋」新开一段，在侧栏的「会话」视图里点一段换过去（见 `tasks::list`）。
//! 换下来的会话停放到 `AgentHub` 接着跑，草稿跟着会话走（见 `hub`）。
//!
//! 分叉另起一段，原编号只用于读历史，见同级模块 fork。
//! 点只有记录的会话时另起一段续上它，对话由 Agent 从它自己的会话文件里读回来。

#[cfg(test)]
use alula_agent::chat::Backend;

use super::{Restore, Session};
use crate::app::App;
use crate::app::agent::AgentFocus;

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

    /// 它在 Agent 那边的会话编号，选了历史会话、还没启动 Agent 时也有。
    pub(in crate::app::agent) fn record_id(&self) -> Option<&str> {
        let restoring = match &self.restore {
            Restore::Id(id) => Some(id.as_str()),
            _ => None,
        };
        self.known_session().or(restoring)
    }
}

impl App {
    /// 窗口第一次要自动续上最近一段时，手机可能已经在后台打开了这个目录的会话：接过来，不去续更早的。
    pub(super) fn take_opened_by_phone(&mut self) {
        let chat = &self.agent.chat;
        let fresh = chat.restore == Restore::Latest && chat.untouched();
        if !fresh || !self.agent.view.input.text().is_empty() {
            return;
        }
        let (backend, dir) = (chat.backend, self.agent_cwd());
        let opened = {
            let mut hub = self.link.shared.agents.borrow_mut();
            let found = (hub.in_dir(&dir))
                .find(|s| s.backend == backend && s.links.worker.is_none())
                .map(|s| s.id);
            found.and_then(|id| hub.take_id(id))
        };
        if let Some(opened) = opened {
            self.show_agent_session(opened);
        }
    }

    /// 「＋」：另开一段会话，原来的停放起来接着跑。原来那段还什么都没做时就用它。
    pub(in crate::app::agent) fn new_agent_session(&mut self) {
        let draft =
            !self.agent.view.input.text().is_empty() || !self.agent.view.attachments.is_empty();
        if self.agent.chat.untouched() && !draft {
            self.agent.chat.restore = Restore::Nothing;
            self.request_redraw();
            return;
        }
        let mut next = self.agent.chat.fresh();
        next.restore = Restore::Nothing;
        next.dir = self.agent_cwd();
        self.show_and_warm(next);
    }

    /// 续上 `backend` 的会话 `id`：开着的（正在看或停放着）就换过去，否则另开一段续上它。
    pub(super) fn open_agent_record(&mut self, record: &super::Record) {
        let (backend, id, title) = (
            record.backend,
            record.session.as_str(),
            record.title.as_str(),
        );
        let chat = &self.agent.chat;
        if chat.backend == backend && chat.record_id() == Some(id) {
            super::saved::opened(backend, id);
            return;
        }
        let dir = self.agent_cwd();
        let parked = {
            let mut hub = self.link.shared.agents.borrow_mut();
            let found = (hub.in_dir(&dir))
                .find(|s| s.backend == backend && s.record_id() == Some(id))
                .map(|s| s.id);
            found.and_then(|found| hub.take_id(found))
        };
        let next = parked.unwrap_or_else(|| {
            // 列表画出来以后可能改过名字、撤销过设备，以文件里现在的为准。
            let now = super::saved::current(record);
            let mut next = self.agent.chat.resuming(&super::Record {
                title: title.to_owned(),
                ..now
            });
            if next.models.is_empty() {
                next.load_cached_models();
            }
            next.dir = dir;
            next
        });
        self.show_and_warm(next);
    }

    /// 面板换成显示 `next`（原来的停放起来），面板开着时启动它的 Agent。
    fn show_and_warm(&mut self, next: Session) {
        self.show_agent_session(next);
        if self.agent_chat_shown() {
            self.warm_agent_chat();
        }
        self.set_focus(crate::app::Focus::Agent(AgentFocus::Input));
        self.relayout();
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests;
