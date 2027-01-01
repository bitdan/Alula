//! 聊天面板上图标按钮的悬停提示（`AgentHover::Chat`，提示框由 `view::tooltip` 画）。

use cpui_render::Rect;
use winc_i18n::t;

use super::background::BackgroundHit;
use super::fault::FaultButtons;
use super::{ChatHit, MenuKind};
use crate::app::App;

/// `hit` 是悬停片刻后显示提示的按钮。
pub(crate) fn has_tip(hit: ChatHit) -> bool {
    matches!(
        hit,
        ChatHit::Workspace(_)
            | ChatHit::Pulls
            | ChatHit::CheckModel(_)
            | ChatHit::New
            | ChatHit::Background(BackgroundHit::Stop(_) | BackgroundHit::Clear)
            | ChatHit::Lead
            | ChatHit::BackToLead
            | ChatHit::Title
            | ChatHit::History
            | ChatHit::Media
            | ChatHit::Find
            | ChatHit::FindPrevious
            | ChatHit::FindNext
            | ChatHit::FindClose
            | ChatHit::Menu(MenuKind::More | MenuKind::Add | MenuKind::Context)
            | ChatHit::Send
            | ChatHit::Detach(_)
            | ChatHit::EditAttachment(_)
            | ChatHit::DismissLive
            | ChatHit::Aside(_)
            | ChatHit::CopyAnswer(_)
            | ChatHit::ForkAnswer(_)
            | ChatHit::ToBottom
            | ChatHit::TurnDiff
            | ChatHit::StepChange(_)
            | ChatHit::Login
            | ChatHit::RetryOpen
            | ChatHit::FreshSession
            | ChatHit::AutoResume
            | ChatHit::Fault(_)
    )
}

impl App {
    /// 图标栏的 Agent 按钮的位置和提示，写法同旁边的 Git 面板按钮；没画按钮时为 `None`。
    pub(crate) fn agent_button_tip(&self) -> Option<(Rect, String)> {
        let text = match self.agent_panel_shown() {
            true => t!("agent-panel-hide"),
            false => t!("agent-panel-show"),
        };
        let action = Some(winc_keymap::Action::AgentChat);
        Some((self.agent.view.button?, winc_layout::with_key(text, action)))
    }

    /// 按钮 `hit` 的位置和提示；它不在面板上时为 `None`。
    pub(crate) fn agent_chat_tip(&self, hit: ChatHit) -> Option<(Rect, String)> {
        let chat = self.agent.chat.get();
        let rect = self.agent.view.hits.iter().find(|(_, h)| *h == hit)?.0;
        let text = match hit {
            ChatHit::Workspace(id) if id == chat.id => {
                let branch = self.chat_workspace_branch()?;
                format!(
                    "{branch} · {} · {}",
                    chat.dir.display(),
                    t!("workspace-actions")
                )
            }
            ChatHit::CheckModel(index) => self.check_tip(index),
            ChatHit::Pulls => super::super::pulls::entry_label(self.chat_pulls()?).into(),
            ChatHit::Lead => t!("agent-lead-detail").into(),
            ChatHit::BackToLead => t!("agent-lead-back").into(),
            ChatHit::Background(_) => Self::agent_background_tip(hit)?.to_owned(),
            ChatHit::New => t!("agent-chat-tip-new").to_owned(),
            ChatHit::Title => t!("agent-task-rename-title").to_owned(),
            ChatHit::History => t!("agent-chat-tip-sessions").to_owned(),
            ChatHit::Media => t!("agent-message-media").to_owned(),
            ChatHit::Find => match winc_keymap::shortcut(winc_keymap::Action::Find) {
                Some(key) => format!("{} ({key})", t!("agent-chat-find")),
                None => t!("agent-chat-find").to_owned(),
            },
            ChatHit::FindPrevious => format!("{} (Shift+Enter)", t!("workspace-find-previous")),
            ChatHit::FindNext => format!("{} (Enter)", t!("workspace-find-next")),
            ChatHit::FindClose => format!("{} (Esc)", t!("agent-chat-find-close")),
            ChatHit::Menu(MenuKind::Add) => t!("agent-chat-tip-add").to_owned(),
            ChatHit::Menu(MenuKind::Context) => t!("agent-context-title").to_owned(),
            ChatHit::Menu(_) => t!("agent-chat-tip-more").to_owned(),
            // 回答中这个按钮是停止。
            ChatHit::Send if chat.busy() => format!("{} (Esc)", t!("agent-chat-tip-stop")),
            ChatHit::Send => format!("{} (Enter)", t!("agent-chat-tip-send")),
            ChatHit::Detach(_) => t!("agent-chat-tip-detach").to_owned(),
            ChatHit::EditAttachment(_) => t!("agent-chat-summary-tip-edit").to_owned(),
            ChatHit::DismissLive => t!("agent-chat-tip-dismiss-live").to_owned(),
            ChatHit::Aside(_) => t!("agent-aside-tip").to_owned(),
            ChatHit::CopyAnswer(_) => t!("agent-chat-tip-copy-answer").to_owned(),
            ChatHit::ForkAnswer(_) => t!("agent-chat-tip-fork-answer").to_owned(),
            ChatHit::ToBottom => t!("agent-chat-tip-bottom").to_owned(),
            ChatHit::TurnDiff => t!("agent-turn-tip-open").to_owned(),
            ChatHit::StepChange(true) => t!("agent-turn-tip-next").to_owned(),
            ChatHit::StepChange(false) => t!("agent-turn-tip-previous").to_owned(),
            _ => return Some((rect, chat.fault_tip(hit)?)),
        };
        Some((rect, text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Hover;
    use crate::app::agent::AgentHover;
    use crate::app::snapshot::{blank_app, shoot_if_asked};

    /// 图标栏的 Agent 按钮有提示，文字跟着面板的开关变。
    #[test]
    fn the_activity_bar_button_has_a_tip() {
        let mut app = blank_app(false);
        app.config.ui_activity_bar = Some(true);
        app.panels.sidebar.visible = true;
        app.settle_animations();
        app.relayout();
        let bar = app.activity_bar_rect().unwrap();
        let rect = winc_layout::activity_tool(bar, 0);
        // 测试里没有事件循环，绘制时不会画出按钮，直接记下它的位置。
        app.agent.view.button = Some(rect);
        app.on_mouse_move(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        assert_eq!(app.pointer.hover, Hover::Agent(AgentHover::Button));
        assert!(app.pointer.hover.has_tooltip());
        let (at, text) = app.agent_tip(AgentHover::Button).unwrap();
        assert_eq!(at, rect);
        assert!(text.starts_with(t!("agent-panel-show")), "{text}");

        app.agent.chat.get_mut().saved_loaded = true;
        app.show_agent_chat_tab();
        app.agent.view.button = Some(rect);
        let (_, text) = app.agent_tip(AgentHover::Button).unwrap();
        assert!(text.starts_with(t!("agent-panel-hide")), "{text}");
    }

    #[test]
    fn icon_buttons_in_the_panel_have_tips() {
        let mut app = blank_app(false);
        app.agent.chat.get_mut().saved_loaded = true;
        app.show_agent_chat_tab();
        shoot_if_asked(&mut app, "agent-tips");
        let (rect, _) = *app
            .agent
            .view
            .hits
            .iter()
            .find(|(_, h)| *h == ChatHit::New)
            .unwrap();
        let hover = app.hover_at(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        assert_eq!(hover, Hover::Agent(AgentHover::Chat(ChatHit::New)));
        assert!(hover.has_tooltip());
        let (_, text) = app.agent_chat_tip(ChatHit::New).unwrap();
        assert!(!text.is_empty());
        assert!(
            app.agent_chat_tip(ChatHit::Send)
                .unwrap()
                .1
                .contains("Enter")
        );
    }
}
