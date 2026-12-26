//! 从窗口的 Agent 面板取出一次提问用的 Agent。

use super::OneShot;
use crate::app::App;

impl App {
    /// 面板里选的 Agent；Agent 模块关着时为 `None`。
    pub(in crate::app) fn agent_one_shot(&mut self) -> Option<OneShot> {
        if self.config.agent_enabled != Some(true) {
            return None;
        }
        // 还没打开过面板时也用上次选的。
        self.load_agent_saved();
        let chat = self.agent.chat.get();
        Some(OneShot {
            backend: chat.backend,
            settings: chat.settings(),
            program: self.agent_program(chat.backend),
        })
    }
}
