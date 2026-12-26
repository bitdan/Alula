//! 排队、重开和 Codex 计划的按钮，见 [`super`]。

use winc_i18n::t;

use super::super::remote::{Op, PlanReply};
use crate::app::agent::AgentFocus;
use crate::app::{App, Focus};

impl App {
    /// 在取完一批事件后发送排队的下一条，见 [`Session::send_waiting`]。
    pub(in crate::app::agent) fn flush_agent_queue(&mut self) {
        if self.agent.chat.get_mut().send_waiting() {
            self.agent.view.follow = true;
        }
    }

    pub(in crate::app::agent::chat) fn retry_agent_open(&mut self, new: bool) {
        if !self.agent.chat.get().flow.failed {
            return;
        }
        if new {
            let waiting = std::mem::take(&mut self.agent.chat.get_mut().flow.waiting);
            self.new_agent_chat();
            self.agent.chat.get_mut().flow.waiting = waiting;
        }
        self.reopen_agent_chat();
    }

    pub(in crate::app::agent::chat) fn act_on_proposal(&mut self, execute: bool) {
        let Some(revision) = self.agent.chat.get().proposal_card() else {
            return;
        };
        let reply = if execute {
            PlanReply::Execute
        } else {
            PlanReply::Revise(None)
        };
        let done = self.run_agent_op(Op::Proposal { revision, reply });
        self.set_focus(Focus::Agent(AgentFocus::Input));
        if !execute {
            self.flash(t!("agent-chat-revise-hint"));
        } else if done.is_ok() {
            self.agent.view.follow = true;
        }
    }
}
