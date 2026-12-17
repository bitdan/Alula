//! 总览：状态怎么算、各窗口和停放着的会话汇总到一处、在一个窗口里答复另一个目录的审批。

use winc_agent::chat::{Approval, ApprovalKind, Event, Remember};

use super::*;
use crate::app::agent::hub::tests::opened;
use crate::winc::Winc;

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
fn a_session_is_seen_only_in_a_focused_window_with_the_chat_shown() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path());
    app.sync_agent_folder();
    app.agent.chat.apply(Event::TurnStarted);
    app.agent.chat.apply(done(None));
    app.window.focused = true;
    app.mark_agent_seen();
    assert_eq!(app.agent.chat.task_state(), TaskState::Done, "标签没开");
    app.show_agent_chat_tab();
    app.window.focused = false;
    app.mark_agent_seen();
    assert_eq!(app.agent.chat.task_state(), TaskState::Done, "窗口不在前台");
    app.window.focused = true;
    app.mark_agent_seen();
    assert_eq!(app.agent.chat.task_state(), TaskState::Idle);
}

#[test]
fn one_window_answers_an_approval_of_another_folder() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(opened(one.path()));
    let b = winc.add_detached(opened(two.path()));
    winc.app(a).sync_agent_folder();
    winc.app(b).sync_agent_folder();
    let app = winc.app(a);
    app.agent.chat.push_for_test(EntryKind::User, "装依赖");
    app.agent.chat.apply(Event::TurnStarted);
    app.agent.chat.apply(command_approval());
    let id = app.agent.chat.id;
    winc.settle_for_test();

    // B 里看到 A 的会话等着答复，卡片上能直接答。
    let row = {
        let app = winc.app(b);
        assert_eq!(app.agent_tasks_asking(), 1);
        let hub = app.link.shared.agents.borrow();
        hub.overview().sessions[0].clone()
    };
    assert_eq!(
        (row.id, row.state, row.window),
        (id, TaskState::Asking, Some(a))
    );
    assert_eq!(row.title, "装依赖");
    let card = row.card.clone().unwrap();
    assert!(card.text.contains("npm install"), "{}", card.text);

    // 卡片画出来以后审批换了一个：不答到新的那个上。
    winc.app(a).agent.chat.cards += 1;
    winc.app(b).answer_agent_task(&row, Decision::Allow);
    winc.settle_for_test();
    assert_eq!(winc.app(a).agent.chat.approvals.len(), 1);
    winc.app(a).agent.chat.cards -= 1;

    winc.app(b).answer_agent_task(&row, Decision::Allow);
    winc.settle_for_test();
    assert!(winc.app(a).agent.chat.approvals.is_empty());
    let hub = |winc: &mut Winc| winc.app(b).link.shared.agents.borrow().overview().clone();
    assert_eq!(hub(&mut winc).sessions[0].state, TaskState::Running);

    // A 关掉以后会话停放着，照样能在 B 里答复。
    winc.app(a).agent.chat.apply(command_approval());
    winc.app(a).request_close_window();
    winc.settle_for_test();
    let row = hub(&mut winc).sessions[0].clone();
    assert_eq!((row.window, row.state), (None, TaskState::Asking));
    winc.app(b).answer_agent_task(&row, Decision::Deny);
    winc.settle_for_test();
    assert_eq!(hub(&mut winc).sessions[0].state, TaskState::Running);
}

#[test]
fn opening_a_parked_session_brings_that_one_back_in_the_window_of_its_folder() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(opened(one.path()));
    let b = winc.add_detached(opened(two.path()));
    winc.app(a).sync_agent_folder();
    // A 里两段会话，都停放起来；要的是先停放的那段。
    winc.app(a)
        .agent
        .chat
        .push_for_test(EntryKind::User, "第一段");
    let first = winc.app(a).agent.chat.id;
    winc.app(a).new_agent_session_for_test();
    winc.app(a)
        .agent
        .chat
        .push_for_test(EntryKind::User, "第二段");
    winc.app(a).request_close_window();
    winc.settle_for_test();
    let row = {
        let app = winc.app(b);
        let hub = app.link.shared.agents.borrow();
        (hub.overview().sessions.iter())
            .find(|r| r.id == first)
            .cloned()
            .unwrap()
    };

    // 没有开着那个目录的窗口：先等着，窗口打开那个目录后显示它。
    winc.app(b).open_agent_task(&row);
    winc.settle_for_test();
    winc.app(b).open_folder_now(one.path());
    winc.app(b).sync_agent_folder();
    winc.settle_for_test();
    assert_eq!(winc.app(b).agent.chat.id, first);
}

impl App {
    fn new_agent_session_for_test(&mut self) {
        let mut next = self.agent.chat.fresh();
        next.dir = self.agent_cwd();
        self.show_agent_session(next);
    }
}

#[test]
fn idle_sessions_stay_folded_until_asked_for_and_history_is_one_click_away() {
    use crate::app::snapshot::{blank_app, shoot_if_asked};
    let mut app = blank_app(false);
    app.agent.chat.saved_loaded = true;
    app.show_agent_chat_tab();
    let row = |id: u64, title: &str, state| TaskRow {
        id,
        window: None,
        dir: PathBuf::from("app"),
        title: title.into(),
        branch: None,
        base: None,
        backend: Backend::Claude,
        session: None,
        state,
        since: None,
        touched: None,
        card: None,
    };
    let rows = [
        row(91, "修复登录超时", TaskState::Running),
        row(92, "看看上游更新", TaskState::Idle),
        row(93, "统计热门项目", TaskState::Idle),
    ];
    app.link.shared.agents.borrow_mut().overview.sessions = rows.to_vec();
    app.show_agent_tasks();
    app.relayout();
    let shown = |app: &App| {
        let sessions = (app.agent.tasks.hits.iter())
            .filter(|(_, hit)| matches!(hit, TaskHit::Session(_)))
            .count();
        assert!(app.agent_tasks_shown());
        sessions
    };
    let click = |app: &mut App, hit: &TaskHit| {
        let rect = (app.agent.tasks.hits.iter())
            .find(|(_, h)| h == hit)
            .unwrap()
            .0;
        assert!(app.click_agent_tasks(rect.x + 5.0, rect.y + 5.0));
    };
    shoot_if_asked(&mut app, "agent-tasks-folded");
    assert_eq!(shown(&app), 1);
    click(&mut app, &TaskHit::Idle);
    shoot_if_asked(&mut app, "agent-tasks-open");
    assert_eq!(shown(&app), 3);
    click(&mut app, &TaskHit::History);
    let menu = app.agent.view.menu.as_ref().unwrap();
    assert_eq!(menu.kind, crate::app::agent::chat::MenuKind::Sessions);
}
