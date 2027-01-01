//! 面板换成显示另一段会话：「＋」、点列表里的一段、接过手机打开的。

use alula_agent::chat::Backend;

use crate::app::App;
use crate::app::agent::AgentFocus;
use crate::app::agent::chat::{Record, saved};
use crate::app::agent::chat::{Restore, Session};

impl App {
    /// 窗口第一次要自动续上最近一段时，手机可能已经在后台打开了这个目录的会话：接过来，不去续更早的。
    pub(in crate::app::agent::chat) fn take_opened_by_phone(&mut self) {
        let chat = self.agent.chat.get();
        let fresh = chat.restore == Restore::Latest && chat.untouched();
        if !fresh || !self.agent.view.input.text().is_empty() {
            return;
        }
        let (backend, dir) = (chat.backend, self.agent_cwd());
        drop(chat);
        let opened = {
            let mut hub = self.link.shared.agents.borrow_mut();
            hub.take_opened(&dir, backend)
        };
        if let Some(opened) = opened {
            self.show_agent_session(opened);
        }
    }

    /// 「＋」：另开一段会话，原来的停放起来接着跑。原来那段还什么都没做时就用它。
    pub(in crate::app::agent) fn new_agent_session(&mut self) {
        let draft =
            !self.agent.view.input.text().is_empty() || !self.agent.view.attachments.is_empty();
        if self.agent.chat.get().untouched() && !draft {
            self.agent.chat.get_mut().existing_tree = None;
            self.agent.chat.get_mut().workspace_isolate = None;
            self.agent.view.place_session = None;
            self.skip_agent_restore();
            self.request_redraw();
            return;
        }
        let next = self.blank_agent_session(self.agent_cwd(), self.agent.chat.get().backend);
        self.show_and_warm(next);
    }

    /// 和 `backend` 新开一段会话，还不启动：显示聊天时再启动。
    pub(in crate::app::agent) fn begin_agent_session(&mut self, backend: Backend) {
        let draft =
            !self.agent.view.input.text().is_empty() || !self.agent.view.attachments.is_empty();
        if self.agent.chat.get().untouched() && !draft {
            self.agent.chat.get_mut().existing_tree = None;
            self.agent.chat.get_mut().workspace_isolate = None;
            self.agent.view.place_session = None;
            self.skip_agent_restore();
            self.switch_agent(backend);
            return;
        }
        let next = self.blank_agent_session(self.agent_cwd(), backend);
        self.show_agent_session(next);
        self.save_agent_choices();
    }

    fn skip_agent_restore(&mut self) {
        let mut chat = self.agent.chat.get_mut();
        if chat.restore == Restore::Latest {
            chat.select_automatic_mode();
        }
        chat.restore = Restore::Nothing;
    }

    /// 目录 `dir` 里一段空白的会话，设置同正在看的这一段。
    pub(in crate::app::agent) fn blank_agent_session(
        &self,
        dir: std::path::PathBuf,
        backend: Backend,
    ) -> Session {
        let mut next = self.agent.chat.get().fresh();
        next.restore = Restore::Nothing;
        next.dir = dir;
        if next.backend != backend {
            next.switch_to(backend);
        }
        next.select_automatic_mode();
        next
    }

    /// 续上 `backend` 的会话 `id`：开着的（正在看或停放着）就换过去，否则另开一段续上它。
    pub(in crate::app::agent::chat) fn open_agent_record(&mut self, record: &Record) {
        let (backend, id) = (record.backend, record.session.as_str());
        let chat = self.agent.chat.get();
        if chat.backend == backend && chat.record_id() == Some(id) {
            saved::opened(backend, id);
            return;
        }
        drop(chat);
        let dir = self.agent_cwd();
        let parked = {
            let mut hub = self.link.shared.agents.borrow_mut();
            hub.take_record(&dir, backend, id)
        };
        let next = parked.unwrap_or_else(|| self.agent.chat.get().opening(record, dir));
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
