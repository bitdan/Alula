//! 点状态条，见 [`super`]。

use super::Strip;
use crate::app::App;

impl App {
    /// 点了状态条上的 `item`：展开着的是它时收起，否则展开它。
    pub(in crate::app::agent::chat) fn toggle_agent_strip(&mut self, item: Strip) {
        let view = &mut self.agent.view;
        view.strip = if self.agent.chat.get().open_strip(view.strip) == Some(item) {
            None
        } else {
            Some(item)
        };
        view.subagents = Default::default();
        view.confirm_discard = false;
        self.request_redraw();
    }
}
