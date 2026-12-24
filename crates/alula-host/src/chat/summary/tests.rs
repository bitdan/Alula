use super::*;
use crate::chat::saved;
use alula_agent::chat::RateLimit;

#[test]
fn antigravity_and_a_spent_quota_leave_the_summary_to_the_target() {
    let mut chat = Session {
        backend: Backend::Antigravity,
        ..Session::default()
    };
    assert_eq!(chat.summary_writer(Backend::Codex), Backend::Codex);
    chat.backend = Backend::Claude;
    assert_eq!(chat.summary_writer(Backend::Codex), Backend::Claude);
    let limit = |resets| RateLimit {
        window: "five_hour".into(),
        used: Some(1.0),
        resets: Some(resets),
        rejected: true,
    };
    chat.limit_reached(&limit(saved::now() + 600));
    assert_eq!(chat.summary_writer(Backend::Codex), Backend::Codex);
    // 已经重置了。
    chat.limit_reached(&limit(saved::now() - 1));
    assert_eq!(chat.summary_writer(Backend::Codex), Backend::Claude);
}

#[test]
fn only_an_agent_that_cannot_stay_read_only_is_replaced() {
    let writers = [(Backend::Codex, 0), (Backend::Claude, 1)];
    let ask = |first: fn() -> AskError| {
        write_summary(&writers, move |n| match n {
            0 => Err(first()),
            _ => Ok("好".into()),
        })
    };
    let text = "好".to_owned();
    let by = Backend::Claude;
    assert_eq!(ask(|| AskError::NotReadOnly), Ok(Written { by, text }));
    assert_eq!(ask(|| AskError::Cancelled), Err(None));
    let spent = ask(|| AskError::Failed("额度用完".into()));
    assert_eq!(spent, Err(Some("额度用完".into())));
    // 没有别的可换：说清楚为什么。
    let none = write_summary(&writers[..1], |_| Err(AskError::NotReadOnly));
    assert!(none.unwrap_err().unwrap().contains("Codex"));
}
