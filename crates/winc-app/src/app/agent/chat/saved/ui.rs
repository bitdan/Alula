//! 窗口这一侧：打开面板时读出记下来的选择，选择变了时写下。

use super::{Record, Saved};
use crate::app::App;

impl App {
    /// 第一次打开面板时读出记下来的选择。
    pub(in crate::app::agent) fn load_agent_saved(&mut self) {
        if self.agent.chat.get().saved_loaded {
            return;
        }
        self.start_session_archive();
        self.agent.chat.get_mut().saved_loaded = true;
        let saved = Saved::load();
        self.agent.chat.get_mut().apply_saved(&saved);
    }

    /// 选择变了：写下来。
    pub(in crate::app::agent::chat) fn save_agent_choices(&self) {
        self.agent.chat.get().save_choices(true);
    }

    /// 这个目录最近的一段会话，Agent 是现在选的那个、又没有正开着时。
    pub(in crate::app::agent) fn latest_agent_record(&self) -> Option<Record> {
        let hub = self.link.shared.agents.borrow();
        hub.latest_record(&self.agent_cwd(), self.agent.chat.get().backend)
    }
}
