//! 窗口自己的会话派活前算好位置。

use crate::app::App;
#[cfg(test)]
use crate::app::agent::{AgentSettings, chat::Session};

impl App {
    #[cfg(test)]
    pub(in crate::app::agent::chat::lead) fn tree_plan(
        &self,
        s: &Session,
        settings: &AgentSettings,
    ) -> Result<alula_host::chat::lead::place::Plan, String> {
        s.tree_plan(settings, self)
    }

    pub(crate) fn prepare_lead_calls(&mut self) {
        if self.agent.chat.get().needs_plan() {
            let plan = self
                .agent
                .chat
                .get()
                .tree_plan(&self.agent_settings(), self);
            self.agent.chat.get_mut().links.plan = Some(plan);
        }
    }

    #[cfg(test)]
    pub(in crate::app::agent::chat::lead) fn start_delegated_tree(&mut self, s: &mut Session) {
        let settings = self.agent_settings();
        if let Some(job) = s.start_delegated_tree(&settings, None, self) {
            job.spawn(&settings, None);
        }
    }
}
