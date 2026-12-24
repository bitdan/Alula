//! Claude 的计划：写好以后这一轮停下来等批准（`ApprovalKind::Plan`），和 Codex 在轮次结束后再决定
//! 不同（见 `flow`）。计划的正文是对话里的一条，卡片上是批准的两种方式和「继续规划」。
//!
//! 「继续规划」只把光标放进输入框：写好意见按 `Enter`，意见就是拒绝的理由，Claude 照着改。这里还有
//! 随计划变化的权限模式和额度提醒的文字。

use alula_agent::chat::{ApprovalKind, Decision, RateLimit};
use winc_i18n::t;

use super::remote::Op;
use super::{EntryKind, Session};
use crate::app::agent::AgentFocus;
use crate::app::{App, Focus};

impl Session {
    /// 最前面的卡片是等待批准的计划。
    pub(crate) fn plan_waiting(&self) -> bool {
        (self.approvals.front()).is_some_and(|a| a.what == ApprovalKind::Plan)
    }

    /// 对等待批准的计划说了修改意见，返回是否交给了 Agent。
    pub(super) fn revise_plan(&mut self, text: &str) -> bool {
        if !self.plan_waiting() {
            return false;
        }
        let sent = (self.approvals.front().zip(self.chat.as_ref()))
            .is_some_and(|(approval, chat)| chat.refuse(&approval.id, text));
        // 没发出说明请求已经收回，卡片同样不用留。
        self.approvals.pop_front();
        self.cards_changed();
        if sent {
            self.push(EntryKind::User, text);
        }
        sent
    }
}

/// 批准计划以后在对话里记的一句。
pub(super) fn approved_text(decision: Decision) -> &'static str {
    match decision {
        Decision::AllowAndRemember => t!("agent-chat-plan-approved-auto"),
        Decision::Allow => t!("agent-chat-plan-approved"),
        Decision::Deny | Decision::Cancel => t!("agent-chat-plan-declined"),
    }
}

/// 额度提醒的文字：哪种额度、用了多少、多久后重置（`now` 是现在的 Unix 秒）。
pub(super) fn limit_text(limit: &RateLimit, now: u64) -> String {
    let window = limit_window(&limit.window);
    let mut text = match limit.used {
        _ if limit.rejected => t!("agent-limit-reached", window = window),
        Some(used) => {
            let percent = (used * 100.0).round() as u64;
            t!("agent-limit-used", window = window, percent = percent)
        }
        None => t!("agent-limit-near", window = window),
    };
    if let Some(left) = limit.resets.and_then(|at| at.checked_sub(now)) {
        text.push_str(&resets_text(left));
    }
    text
}

/// 额度的名字：「5 小时额度」「每周额度」。
pub(crate) fn limit_window(window: &str) -> String {
    match window {
        "five_hour" => t!("agent-limit-five-hour").to_owned(),
        "seven_day" => t!("agent-limit-week").to_owned(),
        "" => t!("agent-limit-other").to_owned(),
        // 例如 `seven_day_opus`：只限某个模型的。
        other => match other.strip_prefix("seven_day_") {
            Some(model) => format!("{} ({model})", t!("agent-limit-week")),
            None => other.to_owned(),
        },
    }
}

/// 「，3 小时后重置」：还有 `left` 秒。
pub(crate) fn resets_text(left: u64) -> String {
    match left {
        0..3600 => t!("agent-limit-resets-minutes", count = left.div_ceil(60)),
        3600..86_400 => t!("agent-limit-resets-hours", count = left / 3600),
        _ => t!("agent-limit-resets-days", count = left / 86_400),
    }
}

/// 「3 小时」：还有 `left` 秒。
pub(super) fn left_text(left: u64) -> String {
    match left {
        0..3600 => t!("agent-limit-left-minutes", count = left.div_ceil(60).max(1)),
        3600..86_400 => t!("agent-limit-left-hours", count = left / 3600),
        _ => t!("agent-limit-left-days", count = left / 86_400),
    }
}

impl App {
    /// 点了审批卡片上的按钮。
    pub(super) fn click_agent_approval(&mut self, decision: Decision) {
        if decision == Decision::Deny && self.agent.chat.plan_waiting() {
            self.set_focus(Focus::Agent(AgentFocus::Input));
            self.flash(t!("agent-chat-revise-hint"));
            return;
        }
        if let Some(card) = self.agent.chat.approval_card() {
            // 没答成时卡片已经换掉，不用另外提示。
            let _ = self.run_agent_op(Op::Approve { card, decision });
        }
    }

    /// 输入框里按了 `Enter`：计划在等批准时，写的是修改意见。返回是否用掉了。
    pub(super) fn revise_agent_plan(&mut self, text: &str) -> bool {
        if !self.agent.chat.plan_waiting() {
            return false;
        }
        let Some(card) = self.agent.chat.approval_card() else {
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

#[cfg(test)]
mod tests {
    use super::super::ChatHit;
    use super::*;
    use crate::app::snapshot::{blank_app, shoot_if_asked};
    use alula_agent::chat::{Approval, Backend, Event, Remember};
    use winc_config::Json;

    fn plan() -> [Event; 2] {
        let id = Json::String("p1".into());
        [
            Event::Proposal {
                id: "p1".into(),
                text: "## 计划\n\n1. 新建 `hello.txt`\n2. 读一遍确认".into(),
                done: true,
            },
            Event::Approval(Approval {
                id,
                what: ApprovalKind::Plan,
                remember: Remember::Session,
                decisions: vec![Decision::AllowAndRemember, Decision::Allow, Decision::Deny],
            }),
        ]
    }

    #[test]
    fn a_plan_offers_two_ways_to_start_and_keeps_waiting_while_revising() {
        for dark in [false, true] {
            let mut app = blank_app(dark);
            app.agent.chat.saved_loaded = true;
            app.show_agent_chat_tab();
            for event in plan() {
                app.agent_chat_event(event);
            }
            let name = ["agent-claude-plan", "agent-claude-plan-dark"][usize::from(dark)];
            shoot_if_asked(&mut app, name);
            let has = |hit| app.agent.view.hits.iter().any(|(_, h)| *h == hit);
            for decision in [Decision::AllowAndRemember, Decision::Allow, Decision::Deny] {
                assert!(has(ChatHit::Approve(decision)), "{decision:?}");
            }
            assert!(!has(ChatHit::ExecutePlan), "那是 Codex 的");
            app.click_agent_approval(Decision::Deny);
            assert!(app.agent.chat.plan_waiting(), "写好意见才拒绝");
            assert_eq!(app.focus, Focus::Agent(AgentFocus::Input));
        }
    }

    #[test]
    fn a_plan_taken_back_leaves_no_card_and_the_text_stays_unsent() {
        let mut app = blank_app(false);
        app.agent.chat.saved_loaded = true;
        for event in plan() {
            app.agent_chat_event(event);
        }
        // 没有进程（已经退出）：意见没有发出去，不能当成发过的。
        assert!(!app.revise_agent_plan("写短一点"));
        assert!(!app.agent.chat.plan_waiting());
        let said = |app: &App| {
            (app.agent.chat.entries.iter())
                .filter(|e| e.kind == EntryKind::User)
                .count()
        };
        assert_eq!(said(&app), 0);
        assert!(!app.revise_agent_plan("没有计划"), "当作普通的提问");
    }

    #[test]
    fn the_mode_follows_the_agent_only_when_one_was_chosen() {
        let mut chat = Session::default();
        chat.apply(Event::ModeChanged("plan".into()));
        assert_eq!(chat.settings().mode, None, "没选过：跟着 Agent 的设置");
        assert_eq!(chat.mode().as_deref(), Some("plan"));
        let settings = chat.settings.entry(Backend::Claude).or_default();
        settings.mode = Some("plan".into());
        assert!(chat.apply(Event::ModeChanged("plan".into())).is_empty());
        let effects = chat.apply(Event::ModeChanged("acceptEdits".into()));
        assert_eq!(effects, [super::super::Effect::ChoicesChanged]);
        assert_eq!(chat.settings().mode.as_deref(), Some("acceptEdits"));
    }

    #[test]
    fn limits_say_which_one_how_much_and_when_it_resets() {
        let mut limit = RateLimit {
            window: "seven_day".into(),
            used: Some(0.78),
            resets: Some(1_000_000 + 3 * 86_400 + 60),
            rejected: false,
        };
        let text = limit_text(&limit, 1_000_000);
        assert!(text.contains("78") && text.contains('3'), "{text}");
        limit.window = "seven_day_opus".into();
        limit.rejected = true;
        limit.resets = Some(5);
        let text = limit_text(&limit, 1_000_000);
        assert!(text.contains("opus") && !text.contains("78"), "{text}");
    }
}
