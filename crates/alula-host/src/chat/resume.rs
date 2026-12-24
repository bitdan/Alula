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

/// 重置以后再等这么多秒。
pub const MARGIN: u64 = 30;
/// 最多隔这么久看一次钟：睡眠唤醒后不至于错过太久。
const CHECK: u64 = 60;

impl Session {
    /// 用完的额度，等着重置；没用完时为 `None`。
    pub fn limit_hit(&self) -> Option<&RateLimit> {
        self.flow.limit.as_ref()
    }

    /// 勾了「重置后自动继续」：到点的 Unix 秒。
    pub fn auto_resume_at(&self) -> Option<u64> {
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
    pub fn toggle_auto_resume(&mut self) {
        self.flow.continue_at = match (self.flow.continue_at, &self.flow.limit) {
            (Some(_), _) => None,
            (None, Some(limit)) => limit.resets.map(|at| at + MARGIN),
            (None, None) => None,
        };
    }

    /// 勾着「重置后自动继续」时：没到点返回下次要看的时刻，到点了发出「继续」。没勾时为 `None`，
    /// 照常按闲置处理。
    pub fn auto_resume_tick(&mut self, now_at: Instant) -> Option<Option<Instant>> {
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

/// 输入框上方那一行左边的字：没勾时是哪种额度用完、多久后重置，勾上以后是多久后自动继续。
pub fn limit_row_text(limit: &RateLimit, auto: Option<u64>, now: u64) -> String {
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
