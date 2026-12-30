use super::*;
use crate::app::agent::chat::{
    EntryKind, Restore, Session,
    saved::{remember, use_file_for_test},
};
use crate::app::agent::hub::tests::opened;
use crate::app::agent::tasks::Line;
use alula_agent::chat::{Event, Past};
use alula_host::schedule::Schedule;
use schedule::Action;

#[test]
fn schedule_first_result_after_migration_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    use_file_for_test(Some(state.path().join("agent-chat.json")));
    let mut first = Session {
        backend: Backend::Claude,
        dir: dir.path().to_owned(),
        session: Some("run-1".into()),
        ..Session::default()
    };
    first.push_for_test(EntryKind::User, "第一次提问");
    remember(&first, None);
    let project = winc_config::Json::String(dir.path().display().to_string()).compact();
    let runs = (1..=12)
        .rev()
        .map(|i| {
            format!(
                r#"{{"at":"2026-12-25 08:00","agent":"claude","record":"run-{i}","state":"done"}}"#
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let file = format!(
        r#"{{"version":"1","serial":"1","zone":"Asia/Shanghai","tasks":[{{
        "id":"1","name":"日报","prompt":"检查","project":{project},"agent":"claude",
        "mode":"default","repeat":"daily","time":"540","paused":true,
        "next":null,"last":null,"runs":[{runs}]
    }}]}}"#
    );
    let path = state.path().join("schedules");
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("tasks.json"), file).unwrap();
    drop(Schedule::for_test(path.clone()).unwrap());
    let mut app = opened(dir.path());
    app.sync_agent_folder();
    app.show_agent_tasks();
    app.link.shared.agents.borrow_mut().schedule = Schedule::for_test(path).unwrap();
    let lines = app.agent_session_lines();
    app.open_agent_line(
        lines
            .iter()
            .find(|l| matches!(l, Line::Schedule { id: 1, .. }))
            .unwrap(),
    );
    let history = |app: &mut App, limit, name: &str| {
        shoot_sized(app, (1280., 1400.), name);
        press(
            app,
            |hit| matches!(hit, OverviewHit::Schedule(Action::History(1,n)) if *n == limit),
        );
    };
    history(&mut app, 10, "history-task");
    history(&mut app, 20, "history-ten");
    shoot_sized(&mut app, (1280., 1400.), "history-twelve");
    press(
        &mut app,
        |hit| matches!(hit, OverviewHit::Schedule(Action::Open(run)) if run.record.as_deref() == Some("run-1")),
    );
    let mut session = app.agent.chat.get_mut();
    assert_eq!(session.restore, Restore::Id("run-1".into()));
    assert_eq!(session.backend, Backend::Claude);
    // 正文由后端恢复；本地测试模拟其返回的历史。
    session.apply(Event::History(vec![
        Past::User("第一次提问".into()),
        Past::Assistant("第一次执行结果".into()),
    ]));
    assert!(session.entries.iter().any(|e| e.text == "第一次执行结果"));
    use_file_for_test(None);
}
