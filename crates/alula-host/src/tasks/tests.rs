//! 总览：状态怎么算、各窗口和停放着的会话汇总到一处、在一个窗口里答复另一个目录的审批。

use super::*;
use alula_agent::chat::{Approval, ApprovalKind, Event, Remember};

fn command_approval() -> Event {
    Event::Approval(Approval {
        id: winc_config::Json::Number(1.0),
        what: ApprovalKind::Command {
            command: "npm install".into(),
            reason: None,
        },
        remember: Remember::No,
        decisions: vec![Decision::Allow, Decision::Deny],
    })
}

fn done(error: Option<&str>) -> Event {
    Event::TurnDone {
        status: "completed".into(),
        error: error.map(str::to_owned),
    }
}

#[test]
fn the_state_follows_the_session_and_news_is_told_once() {
    let mut session = Session::default();
    assert_eq!(session.task_state(), TaskState::Idle);
    session.apply(Event::TurnStarted);
    assert_eq!(session.task_state(), TaskState::Running);
    let before = session.task_state();
    session.apply(command_approval());
    assert_eq!(session.task_state(), TaskState::Asking);
    assert!(matches!(
        session.news_since(before),
        Some((NoticeKind::Warning, _))
    ));
    assert_eq!(session.news_since(TaskState::Asking), None, "没变不再说");
    session.approvals.clear();
    session.apply(done(None));
    assert_eq!(session.task_state(), TaskState::Done);
    session.apply(Event::TurnStarted);
    session.apply(done(Some("503")));
    assert_eq!(session.task_state(), TaskState::Failed);
    assert!(matches!(
        session.news_since(TaskState::Running),
        Some((NoticeKind::Error, _))
    ));
    // 打断的不算出错。
    session.apply(Event::TurnStarted);
    session.apply(Event::TurnDone {
        status: "interrupted".into(),
        error: None,
    });
    assert_eq!(session.task_state(), TaskState::Idle);
}

#[test]
fn news_names_the_session_like_the_list_does() {
    let mut session = Session::default();
    session.dir = PathBuf::from("F:/work/fix-login-alt2");
    let agent = session.backend.name();
    // 等你处理、出错、答完三种都用同一个名字。
    let news = |s: &mut Session| {
        s.apply(Event::TurnStarted);
        s.apply(command_approval());
        let asks = s.news_since(TaskState::Running).unwrap().1;
        s.approvals.clear();
        s.apply(done(Some("503")));
        let failed = s.news_since(TaskState::Running).unwrap().1;
        s.apply(Event::TurnStarted);
        s.apply(done(None));
        let finished = s.news_since(TaskState::Running).unwrap().1;
        [asks, failed, finished]
    };
    let named = |name: &str| {
        [
            t!("agent-chat-parked-asks", agent = agent, name = name),
            t!("agent-chat-parked-failed", agent = agent, name = name),
            t!("agent-chat-parked-done", agent = agent, name = name),
        ]
    };
    assert_eq!(news(&mut session), named("fix-login-alt2"), "没有标题");
    session.push_for_test(EntryKind::User, "修复 登录\n还有别的");
    assert_eq!(news(&mut session), named("修复 登录"));
    session.rename("登录任务");
    assert_eq!(news(&mut session), named("登录任务"), "用户改的名字优先");
    session.name = Some(format!("第一行\n  {}", "长".repeat(60)));
    let short = format!("第一行 {}…", "长".repeat(35));
    assert_eq!(short.chars().count(), NEWS_NAME_LIMIT);
    assert_eq!(news(&mut session), named(&short));
}

#[test]
fn a_session_with_only_startup_notes_is_not_listed() {
    let mut session = Session::default();
    assert!(session.task_row(None).is_none());
    session.apply(Event::Hint("MCP 服务启动失败".into()));
    session.push_for_test(EntryKind::Error, "启动失败");
    assert!(session.task_row(None).is_none());
    // 建工作树失败后停放着：问题还在草稿里，要找得到。
    session.draft = Some(Default::default());
    assert!(session.task_row(None).is_some());
    session.draft = None;
    session.push_for_test(EntryKind::User, "问");
    assert!(session.task_row(None).is_some());
}

#[test]
fn elapsed_only_wakes_for_a_visible_timer() {
    let start = std::time::Instant::now();
    let now = start + std::time::Duration::from_millis(2410);
    assert_eq!(super::elapsed_deadline(now, None), None);
    assert_eq!(
        super::elapsed_deadline(now, Some(start)),
        Some(start + std::time::Duration::from_secs(3))
    );
}
