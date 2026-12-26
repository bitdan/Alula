//! 输入框上方那一行的勾选。

use crate::app::App;

impl App {
    /// 点了「重置后自动继续」。
    pub(in crate::app::agent::chat) fn toggle_agent_auto_resume(&mut self) {
        self.agent.chat.get_mut().toggle_auto_resume();
        self.request_redraw();
    }
}
