//! 额度用完以后「重置后自动继续」：用完的那一轮停下时，输入框上方一行写哪种额度用完、多久后重置，
//! 右边一个勾选。勾上以后到重置时刻（多等半分钟，免得刚好卡在边上又被拒）替用户发一句「继续」。
//!
//! 等的时候进程不按闲置结束（见 `hub` 的 `rest`），不然到点了还得重新启动、续上会话。用户自己先
//! 接着问了、这一轮正常做完了，就不用再等。按 Unix 时间算，睡眠唤醒以后也对。

use std::time::{Duration, Instant};

use alula_agent::chat::{Input, RateLimit};
use winc_i18n::t;

use super::Session;
use super::flow::Submission;
use super::saved::now;
use crate::app::App;

/// 重置以后再等这么多秒。
const MARGIN: u64 = 30;
/// 最多隔这么久看一次钟：睡眠唤醒后不至于错过太久。
const CHECK: u64 = 60;

impl Session {
    /// 用完的额度，等着重置；没用完时为 `None`。
    pub(crate) fn limit_hit(&self) -> Option<&RateLimit> {
        self.flow.limit.as_ref()
    }

    /// 勾了「重置后自动继续」：到点的 Unix 秒。
    pub(crate) fn auto_resume_at(&self) -> Option<u64> {
        self.flow.continue_at
    }

    /// Agent 说额度用完了：记下来，界面上可以勾「重置后自动继续」。不知道什么时候重置的不记。
    pub(super) fn limit_reached(&mut self, limit: &RateLimit) {
        if limit.rejected && limit.resets.is_some() {
            self.flow.limit = Some(limit.clone());
        }
    }

    /// 这一轮正常做完了：额度显然又能用了，不用再等。
    pub(super) fn limit_cleared(&mut self) {
        self.flow.limit = None;
        self.flow.continue_at = None;
    }

    /// 勾上或去掉「重置后自动继续」。
    pub(crate) fn toggle_auto_resume(&mut self) {
        self.flow.continue_at = match (self.flow.continue_at, &self.flow.limit) {
            (Some(_), _) => None,
            (None, Some(limit)) => limit.resets.map(|at| at + MARGIN),
            (None, None) => None,
        };
    }

    /// 勾着「重置后自动继续」时：没到点返回下次要看的时刻，到点了发出「继续」。没勾时为 `None`，
    /// 照常按闲置处理。
    pub(crate) fn auto_resume_tick(&mut self, now_at: Instant) -> Option<Option<Instant>> {
        let at = self.flow.continue_at?;
        let left = at.saturating_sub(now());
        if left > 0 {
            return Some(Some(now_at + Duration::from_secs(left.min(CHECK))));
        }
        self.limit_cleared();
        // 用户已经自己接着问了。
        if !self.busy() {
            let text = t!("agent-limit-continue-prompt").to_owned();
            self.flow.waiting.push_front(Submission {
                sent: None,
                shown: text.clone(),
                input: vec![Input::Text(text)],
            });
            self.flow.deliver();
            self.send_waiting();
        }
        Some(None)
    }
}

impl App {
    /// 点了「重置后自动继续」。
    pub(super) fn toggle_agent_auto_resume(&mut self) {
        self.agent.chat.toggle_auto_resume();
        self.request_redraw();
    }
}

/// 输入框上方那一行左边的字：没勾时是哪种额度用完、多久后重置，勾上以后是多久后自动继续。
pub(crate) fn limit_row_text(limit: &RateLimit, auto: Option<u64>, now: u64) -> String {
    match auto {
        Some(at) => {
            let left = at.saturating_sub(now);
            t!(
                "agent-limit-auto-armed",
                when = super::plan::left_text(left)
            )
        }
        None => super::plan::limit_text(limit, now),
    }
}

#[cfg(test)]
mod tests {
    use alula_agent::chat::Event;

    use super::*;
    use crate::app::agent::chat::EntryKind;

    fn rejected(resets: u64) -> Event {
        Event::RateLimit(RateLimit {
            window: "five_hour".into(),
            used: Some(1.0),
            resets: Some(resets),
            rejected: true,
        })
    }

    #[test]
    fn a_used_up_limit_can_be_set_to_continue_after_the_reset() {
        let mut app = crate::app::snapshot::blank_app(false);
        app.agent.chat.saved_loaded = true;
        app.show_agent_chat_tab();
        app.agent.chat.push(EntryKind::User, "改一下");
        app.agent.chat.flow.begin_turn();
        let resets = now() + 3 * 3600;
        app.agent_chat_event(rejected(resets));
        app.agent_chat_event(Event::TurnDone {
            status: "failed".into(),
            error: Some("You've hit your limit".into()),
        });
        let chat = &app.agent.chat;
        assert!(chat.limit_hit().is_some());
        assert_eq!(chat.auto_resume_at(), None);
        crate::app::snapshot::shoot_if_asked(&mut app, "agent-limit-reached");
        let hit = super::super::ChatHit::AutoResume;
        assert!(app.agent.view.hits.iter().any(|(_, h)| *h == hit));

        app.toggle_agent_auto_resume();
        assert_eq!(app.agent.chat.auto_resume_at(), Some(resets + MARGIN));
        crate::app::snapshot::shoot_if_asked(&mut app, "agent-limit-armed");
        // 没到点：等着，不发。
        let later = app.agent.chat.auto_resume_tick(Instant::now());
        assert!(matches!(later, Some(Some(_))));

        // 到点了：没有连着 Agent 时「继续」排在队首，连上就发。
        app.agent.chat.flow.continue_at = Some(now() - 1);
        assert_eq!(app.agent.chat.auto_resume_tick(Instant::now()), Some(None));
        assert_eq!(
            app.agent.chat.flow.waiting_for_test()[0],
            t!("agent-limit-continue-prompt")
        );
        assert!(app.agent.chat.limit_hit().is_none());

        // 再勾一次就去掉。
        app.agent_chat_event(rejected(resets));
        app.agent.chat.toggle_auto_resume();
        app.agent.chat.toggle_auto_resume();
        assert_eq!(app.agent.chat.auto_resume_at(), None);
    }

    #[test]
    fn a_turn_that_completes_forgets_the_limit() {
        let mut app = crate::app::snapshot::blank_app(false);
        app.agent.chat.saved_loaded = true;
        app.agent_chat_event(rejected(now() + 60));
        app.agent.chat.toggle_auto_resume();
        app.agent_chat_event(Event::TurnDone {
            status: "completed".into(),
            error: None,
        });
        assert!(app.agent.chat.limit_hit().is_none());
        assert_eq!(app.agent.chat.auto_resume_at(), None);
    }
}
