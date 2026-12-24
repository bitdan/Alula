//! 派活时借用窗口的部分。

use crate::app::App;
use crate::app::agent::chat::Session;
use crate::app::agent::{AgentSettings, Waker};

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
        if self.agent.chat.needs_plan() {
            let plan = self.agent.chat.tree_plan(&self.agent_settings(), self);
            self.agent.chat.links.plan = Some(plan);
        }
    }

    pub(crate) fn prepare_parked_calls(&self, settings: &AgentSettings) {
        let mut hub = self.link.shared.agents.borrow_mut();
        hub.prepare_calls(settings, self);
    }

    // 先取出待办会话，启动后台工作时不借用会话表。
    pub(crate) fn start_delegated_trees(&mut self, settings: &AgentSettings, waker: Option<Waker>) {
        let mut pending: Vec<_> = self
            .link
            .shared
            .agents
            .borrow_mut()
            .parked
            .extract_if(.., |s| s.links.pending.is_some())
            .collect();
        for s in &mut pending {
            self.start_delegated_tree(s, settings, waker.clone());
        }
        self.link.shared.agents.borrow_mut().parked.extend(pending);
    }

    pub(in crate::app::agent::chat::lead) fn start_delegated_tree(
        &mut self,
        s: &mut Session,
        settings: &AgentSettings,
        waker: Option<Waker>,
    ) {
        if let Some(job) = s.start_delegated_tree(settings, waker, self) {
            self.spawn_tree(job);
        }
    }
}
