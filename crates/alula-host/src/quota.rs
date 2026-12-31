//! 各 Agent 的额度用了多少，给状态栏：Agent 每次请求后报一份（`Event::Quota`），记最新的。
//!
//! 额度是账号的，不是会话的：同一个 Agent 的几段会话、几个窗口看到的是同一份，所以记在进程里，
//! 谁收到都往这里写。

use std::sync::Mutex;

use alula_agent::chat::{Backend, RateLimit};
pub use alula_remote::{Quota, QuotaWindow};
use winc_i18n::t;

use super::chat::limit_window;

/// 用到这么多就在状态栏上标警告。
const WARN_AT: f64 = 0.8;

static QUOTA: Mutex<Vec<(Backend, Vec<RateLimit>)>> = Mutex::new(Vec::new());

/// 记下 `backend` 最新的一份。
pub fn record(backend: Backend, limits: Vec<RateLimit>) {
    let mut all = QUOTA
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    all.retain(|(b, _)| *b != backend);
    all.push((backend, limits));
}

/// `backend` 最近一份；还没收到时为空。
pub fn latest(backend: Backend) -> Vec<RateLimit> {
    let all = QUOTA
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    (all.iter())
        .find(|(b, _)| *b == backend)
        .map(|(_, l)| l.clone())
        .unwrap_or_default()
}

/// 后台查询返回时，保留期间会话或另一个总览收到的新额度。
pub fn update_codex(before: &[RateLimit], limits: Vec<RateLimit>) {
    if limits.is_empty() {
        return;
    }
    let mut all = QUOTA
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match all
        .iter_mut()
        .find(|(backend, _)| *backend == Backend::Codex)
    {
        Some((_, current)) if current == before => *current = limits,
        None if before.is_empty() => all.push((Backend::Codex, limits)),
        _ => {}
    }
}

/// 各 Agent 剩下多少：只有报过额度的 Agent，最紧的一种在前。`now` 是现在的 Unix 秒。
pub fn left(now: u64) -> Vec<Quota> {
    let of = |backend: Backend| {
        let mut windows: Vec<QuotaWindow> = (latest(backend).iter())
            .filter(|limit| limit.used.is_some() || limit.rejected)
            .map(|limit| {
                let stale = limit.resets.is_some_and(|at| at <= now);
                let used = match limit.used {
                    _ if stale => 0.0,
                    _ if limit.rejected => 1.0,
                    used => used.unwrap_or(0.0),
                };
                QuotaWindow {
                    name: short_window(&limit.window),
                    left: (100.0 - (used * 100.0).round()).clamp(0.0, 100.0) as u8,
                    resets: limit
                        .resets
                        .filter(|_| !stale)
                        .map(alula_remote::utc::from_seconds),
                }
            })
            .collect();
        windows.sort_by_key(|window| window.left);
        (!windows.is_empty()).then(|| Quota {
            agent: backend.key().to_owned(),
            windows,
        })
    };
    Backend::ALL.into_iter().filter_map(of).collect()
}

/// 状态栏上的一项：「Claude · 5 小时 27% · 每周 16%」。快用完时前面一个警告记号、后面写多久后
/// 重置；用完了是出错记号。过了重置时刻的那种按 0% 算（Agent 下次请求才会报新的）。
pub fn status_text(backend: Backend, limits: &[RateLimit], now: u64) -> Option<String> {
    // 最要紧的一种：第几个、用完了没有、用了多少。
    let mut worst: Option<(usize, bool, f64)> = None;
    let mut parts = Vec::new();
    for (i, limit) in limits.iter().enumerate() {
        let stale = limit.resets.is_some_and(|at| at <= now);
        let used = if stale {
            0.0
        } else {
            limit.used.unwrap_or(0.0)
        };
        let rejected = limit.rejected && !stale;
        let percent = (used * 100.0).round().min(100.0) as u64;
        parts.push(t!(
            "agent-quota-window",
            window = short_window(&limit.window),
            percent = percent
        ));
        if (rejected || used >= WARN_AT) && worst.is_none_or(|(_, r, u)| (rejected, used) > (r, u))
        {
            worst = Some((i, rejected, used));
        }
    }
    if parts.is_empty() {
        return None;
    }
    // 多久后重置写在快用完的那种后面。
    if let Some((i, _, _)) = worst
        && let Some(left) = limits[i].resets.and_then(|at| at.checked_sub(now))
    {
        parts[i].push_str(&super::chat::resets_text(left));
    }
    let mut text = String::new();
    if let Some((_, rejected, _)) = worst {
        text.push(if rejected { '\u{E000}' } else { '\u{E001}' });
        text.push(' ');
    }
    text.push_str(backend.name());
    for part in parts {
        text.push_str(" · ");
        text.push_str(&part);
    }
    Some(text)
}

/// 状态栏地方小：「5 小时」「每周」，不带「额度」两个字。
fn short_window(window: &str) -> String {
    match window {
        "five_hour" => t!("agent-quota-five-hour").to_owned(),
        "seven_day" => t!("agent-quota-week").to_owned(),
        other => limit_window(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(window: &str, used: f64, resets: u64, rejected: bool) -> RateLimit {
        RateLimit {
            window: window.into(),
            used: Some(used),
            resets: Some(resets),
            rejected,
        }
    }

    #[test]
    fn the_status_bar_marks_the_limit_that_is_running_out() {
        let calm = [
            limit("five_hour", 0.27, 5000, false),
            limit("seven_day", 0.16, 9000, false),
        ];
        let text = status_text(Backend::Claude, &calm, 1000).unwrap();
        assert!(text.starts_with("Claude"), "{text}");
        assert!(text.contains("27%") && text.contains("16%"), "{text}");

        let tight = [
            limit("five_hour", 0.92, 4600, false),
            limit("seven_day", 0.5, 9000, false),
        ];
        let text = status_text(Backend::Codex, &tight, 1000).unwrap();
        assert!(text.starts_with('\u{E001}'), "{text}");
        assert!(text.contains('1'), "{text}");

        let out = [limit("five_hour", 1.0, 4600, true)];
        assert!(
            status_text(Backend::Claude, &out, 1000)
                .unwrap()
                .starts_with('\u{E000}')
        );
        // 过了重置时刻：不再标红。
        let reset = status_text(Backend::Claude, &out, 5000).unwrap();
        assert!(
            !reset.starts_with('\u{E000}') && reset.contains("0%"),
            "{reset}"
        );
        assert_eq!(status_text(Backend::Claude, &[], 0), None);
    }

    #[test]
    fn what_is_left_puts_the_tightest_first_and_forgets_past_limits() {
        // 测试共用一份，用别的测试不碰的 Agent。
        let backend = Backend::Antigravity;
        record(
            backend,
            vec![
                limit("five_hour", 0.27, 5000, false),
                limit("seven_day", 0.9, 9000, false),
                limit("seven_day_opus", 0.4, 9000, true),
                RateLimit {
                    used: None,
                    ..limit("unknown", 0., 5000, false)
                },
            ],
        );
        let of = |now| {
            let all = left(now);
            let found = all.into_iter().find(|q| q.agent == backend.key());
            found.unwrap().windows
        };
        let left: Vec<u8> = of(1000).iter().map(|w| w.left).collect();
        assert_eq!(left, [0, 10, 73]);
        assert_eq!(of(1000)[2].resets, Some(5_000_000));
        assert!(of(9000).iter().all(|w| w.left == 100 && w.resets.is_none()));
        record(backend, Vec::new());
    }
}
