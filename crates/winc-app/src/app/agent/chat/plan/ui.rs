//! 审批卡片和计划修改意见的操作，见 [`super`]。

use alula_agent::chat::Decision;
use winc_i18n::t;

use super::super::remote::Op;
use crate::app::agent::AgentFocus;
use crate::app::{App, Focus};

impl App {
    /// 点了审批卡片上的按钮。
    pub(in crate::app::agent::chat) fn click_agent_approval(&mut self, decision: Decision) {
        if decision == Decision::Deny && self.agent.chat.get().plan_waiting() {
            self.set_focus(Focus::Agent(AgentFocus::Input));
            self.flash(t!("agent-chat-revise-hint"));
            return;
        }
        let card = self.agent.chat.get().approval_card();
        if let Some(card) = card {
            // 没答成时卡片已经换掉，不用另外提示。
            let _ = self.run_agent_op(Op::Approve { card, decision });
        }
    }

    /// 输入框里按了 `Enter`：计划在等批准时，写的是修改意见。返回是否用掉了。
    pub(in crate::app::agent::chat) fn revise_agent_plan(&mut self, text: &str) -> bool {
        if !self.agent.chat.get().plan_waiting() {
            return false;
        }
        let Some(card) = self.agent.chat.get().approval_card() else {
            return false;
        };
        let text = text.to_owned();
        let revised = self.run_agent_op(Op::Revise { card, text }).is_ok();
        if revised {
            self.agent.view.follow = true;
        }
        revised
    }
}
