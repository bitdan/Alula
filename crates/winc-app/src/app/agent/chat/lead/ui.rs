//! 指挥开关。

use winc_i18n::t;

use crate::app::App;

impl App {
    /// 在空闲时切换指挥工具。
    pub(crate) fn toggle_agent_leads(&mut self) {
        let s = &mut self.agent.chat;
        if !s.can_lead() {
            return;
        }
        if s.active() || s.links.unfinished {
            self.flash(t!("agent-lead-busy"));
            return;
        }
        s.toggle_leads();
        self.request_redraw();
    }
}
