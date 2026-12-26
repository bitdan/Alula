//! 出错诊断卡片上的按钮：[`FaultAction`] 对应到哪个 [`ChatHit`]，点了以后做什么，见 [`super`]。

use alula_agent::chat::Backend;
use winc_i18n::t;

use super::super::handoff::MoreAction;
use super::super::{ChatHit, MenuKind, Session};
use super::{Fault, FaultAction, FaultHit};
use crate::app::App;

impl From<FaultAction> for ChatHit {
    fn from(action: FaultAction) -> Self {
        match action {
            FaultAction::RetryOpen => ChatHit::RetryOpen,
            FaultAction::FreshSession => ChatHit::FreshSession,
            FaultAction::Login => ChatHit::Login,
            FaultAction::AutoResume => ChatHit::AutoResume,
            FaultAction::Card(hit) => ChatHit::Fault(hit),
        }
    }
}

/// `hit` 在卡片上做什么；不是卡片上的为 `None`。
fn action(hit: ChatHit) -> Option<FaultAction> {
    Some(match hit {
        ChatHit::RetryOpen => FaultAction::RetryOpen,
        ChatHit::FreshSession => FaultAction::FreshSession,
        ChatHit::Login => FaultAction::Login,
        ChatHit::AutoResume => FaultAction::AutoResume,
        ChatHit::Fault(hit) => FaultAction::Card(hit),
        _ => return None,
    })
}

/// 卡片上的按钮，按能点的地方说。
pub(crate) trait FaultButtons {
    /// 卡片上的按钮，第一个是推荐的。只给现在真的能用的。
    fn fault_buttons(&self, fault: &Fault) -> Vec<ChatHit>;
    /// 按钮 `hit` 的文字。
    fn fault_label(&self, hit: ChatHit) -> String;
    /// 按钮 `hit` 的悬停说明；不是这张卡片上的为 `None`。
    fn fault_tip(&self, hit: ChatHit) -> Option<String>;
}

impl FaultButtons for Session {
    fn fault_buttons(&self, fault: &Fault) -> Vec<ChatHit> {
        (self.fault_actions(fault).into_iter())
            .map(ChatHit::from)
            .collect()
    }

    fn fault_label(&self, hit: ChatHit) -> String {
        action(hit).map_or_else(
            || t!("agent-chat-retry").into(),
            |action| self.fault_action_label(action),
        )
    }

    fn fault_tip(&self, hit: ChatHit) -> Option<String> {
        self.fault_action_tip(action(hit)?)
    }
}

impl App {
    /// 点了卡片上的 `hit`。
    pub(in crate::app::agent::chat) fn press_agent_fault(&mut self, hit: FaultHit) {
        match hit {
            FaultHit::Retry => self.retry_agent_fault(),
            FaultHit::Stop => self.stop_agent(),
            FaultHit::Settings => {
                use winc_layout::{AgentSetting, Setting};
                let setting = match self.agent.chat.get().backend {
                    Backend::Claude => Setting::Agent(AgentSetting::ClaudePath),
                    Backend::Codex => Setting::Agent(AgentSetting::CodexPath),
                    Backend::Antigravity => Setting::Agent(AgentSetting::AntigravityPath),
                };
                self.open_settings_target(crate::winc::SettingsTarget::Setting(setting));
            }
            FaultHit::Model => {
                let menu = ChatHit::Menu(MenuKind::Model);
                if let Some(anchor) = self.agent_hit_rect(menu) {
                    self.toggle_agent_menu(MenuKind::Model, anchor);
                }
            }
            FaultHit::Compact => self.compact_agent_chat(),
            FaultHit::New if self.agent.chat.get().flow.failed => self.retry_agent_open(true),
            FaultHit::New => self.new_agent_session(),
            FaultHit::Carry(to) => {
                let action = MoreAction::Carry(to);
                if self.agent.chat.get().more_actions().contains(&action) {
                    self.run_more(action);
                }
            }
            FaultHit::Details => {
                if let Some(fault) = &mut self.agent.chat.get_mut().faults.shown {
                    fault.open = !fault.open;
                }
            }
            FaultHit::Copy => {
                let raw = self.agent.chat.get().fault().map(|f| f.raw.clone());
                if let Some(raw) = raw {
                    self.set_clipboard(raw, false);
                    self.flash(t!("agent-fault-copied"));
                }
            }
            FaultHit::Close => self.agent.chat.get_mut().close_fault(),
        }
    }

    fn retry_agent_fault(&mut self) {
        if self.agent.chat.get().busy() || self.agent.chat.get().fault().is_none() {
            return;
        }
        let restarts = self.agent.chat.get().fault_restarts();
        let compacting = (self.agent.chat.get().fault()).is_some_and(|f| f.compacting);
        if compacting && !restarts {
            self.compact_agent_chat();
            self.request_redraw();
            return;
        }
        let continues = self.agent.chat.get_mut().prepare_retry();
        if restarts {
            self.agent.chat.get_mut().stop();
            if !self.start_agent_chat(None) {
                return;
            }
        }
        if continues {
            self.agent.chat.get_mut().flow.send_one();
            self.flush_agent_queue();
        }
        self.agent.view.follow = true;
    }
}
