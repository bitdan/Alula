//! Codex 的额度：`account/rateLimits/updated` 每次请求后给一份 `RateLimitSnapshot`，`primary`
//! 通常是 5 小时的、`secondary` 是每周的（按 `windowDurationMins` 认，不按位置）。
//!
//! 和 Claude 一样，状态栏要每一份（[`Event::Quota`]），对话里只在用到 90%、用完时各说一次
//! （[`Event::RateLimit`]）。

use super::{Event, Handled, Json, Session};
use crate::chat::RateLimit;

/// 用到这么多就提醒一次。
const WARN_AT: f64 = 0.9;

/// 按窗口长度起的名字，和 Claude 的一样；认不出的写成「N 分钟」由界面原样显示。
fn window_name(minutes: Option<f64>) -> String {
    match minutes.map(|m| m as u64) {
        Some(300) => "five_hour".to_owned(),
        Some(10_080) => "seven_day".to_owned(),
        Some(m) => format!("{m}m"),
        None => String::new(),
    }
}

fn window(json: &Json, reached: bool) -> Option<RateLimit> {
    let used = json.get("usedPercent")?.as_number()? / 100.0;
    Some(RateLimit {
        window: window_name(json.get("windowDurationMins").and_then(Json::as_number)),
        used: Some(used),
        resets: (json.get("resetsAt").and_then(Json::as_number)).map(|at| at as u64),
        rejected: used >= 1.0 || reached,
    })
}

impl Session {
    pub(super) fn rate_limits(&mut self, params: &Json, out: &mut Handled) {
        let Some(snapshot) = params.get("rateLimits") else {
            return;
        };
        let reached = snapshot
            .get("rateLimitReachedType")
            .is_some_and(|t| t.as_str().is_some());
        let mut quota: Vec<_> = ["primary", "secondary"]
            .iter()
            .filter_map(|key| snapshot.get(key))
            .filter_map(|w| window(w, false))
            .collect();
        // 只说用完了、没说是哪一种时，算在用得最多的那种上。
        if reached
            && !quota.iter().any(|q| q.rejected)
            && let Some(most) =
                (quota.iter_mut()).max_by(|a, b| a.used.partial_cmp(&b.used).unwrap())
        {
            most.rejected = true;
        }
        for limit in &quota {
            let used = limit.used.unwrap_or(0.0);
            let step = if limit.rejected {
                "rejected"
            } else if used >= WARN_AT {
                "warning"
            } else {
                continue;
            };
            // 每次重置以后可以再说一次。
            let key = format!("{} {step} {:?}", limit.window, limit.resets);
            if self.hints.insert(("limit", key)) {
                out.events.push(Event::RateLimit(limit.clone()));
            }
        }
        if !quota.is_empty() {
            quota.sort_by(|a, b| a.window.cmp(&b.window));
            out.events.push(Event::Quota(quota));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_limits_without_starting_a_thread() {
        use crate::chat::Protocol;
        for snapshot in [
            r#"{"primary":{"usedPercent":27,"windowDurationMins":300}}"#,
            "{}",
        ] {
            let mut session = Session::default();
            let sent = session.read_quota();
            assert_eq!(sent.len(), 3);
            assert!(sent[0].contains("initialize") && sent[1].contains("initialized"));
            assert!(sent[2].contains("account/rateLimits/read"));
            let id = session.next_id;
            let reply = format!(r#"{{"id":{id},"result":{{"rateLimits":{snapshot}}}}}"#);
            let events = session.handle(&reply).events;
            assert!(
                matches!(events.as_slice(), [Event::Quota(q)] if q.first().and_then(|l| l.used) == (snapshot != "{}").then_some(0.27))
            );
        }
    }

    fn update(primary: u32, secondary: u32, reached: bool) -> String {
        let reached = if reached {
            r#""rate_limit_reached""#
        } else {
            "null"
        };
        format!(
            r#"{{"method":"account/rateLimits/updated","params":{{"rateLimits":{{"primary":{{"usedPercent":{primary},"windowDurationMins":300,"resetsAt":1797573600}},"secondary":{{"usedPercent":{secondary},"windowDurationMins":10080,"resetsAt":1798117200}},"rateLimitReachedType":{reached}}}}}}}"#
        )
    }

    fn limits(events: &[Event]) -> (Vec<RateLimit>, Vec<RateLimit>) {
        let mut quota = Vec::new();
        let mut notes = Vec::new();
        for event in events {
            match event {
                Event::Quota(q) => quota.clone_from(q),
                Event::RateLimit(l) => notes.push(l.clone()),
                _ => {}
            }
        }
        (quota, notes)
    }

    #[test]
    fn every_update_feeds_the_status_bar_and_warnings_come_once() {
        let mut session = Session::default();
        let (quota, notes) = limits(&session.handle(&update(27, 16, false)).events);
        assert_eq!(quota.len(), 2);
        assert_eq!(quota[0].window, "five_hour");
        assert_eq!(quota[0].used, Some(0.27));
        assert_eq!(quota[0].resets, Some(1_797_573_600));
        assert!(notes.is_empty());

        let (_, notes) = limits(&session.handle(&update(92, 40, false)).events);
        assert_eq!(notes.len(), 1);
        assert!(!notes[0].rejected);
        let (_, again) = limits(&session.handle(&update(95, 40, false)).events);
        assert!(again.is_empty());

        let (quota, notes) = limits(&session.handle(&update(97, 40, true)).events);
        assert!(quota[0].rejected && !quota[1].rejected);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].rejected);
    }
}
