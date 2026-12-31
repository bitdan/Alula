//! 会话在窗口和进程之间交接。进程那几条用一个假的 `claude`：按固定的时刻送出两轮回答。

use super::*;
use crate::app::agent::chat::EntryKind;
use crate::app::snapshot::blank_app;
use crate::app::{App, CloseRequest};
use crate::winc::Winc;
use alula_agent::chat::{
    Approval, ApprovalKind, Backend, Chat, Decision, Event, Remember, Settings,
};
use std::path::Path;
use std::time::{Duration, Instant};

mod windows;

pub(in crate::app::agent) use alula_host::hub::test_support::{fake_claude, says};

/// 让窗口的会话接上假的 `claude`，排好两条消息，第一条已经发出。
pub(in crate::app::agent) fn start_two_turns(app: &mut App, dir: &Path) {
    let program = fake_claude(dir);
    let settings = Settings::default();
    let chat = Chat::start(Backend::Claude, dir, &settings, None, Some(&program), || {});
    app.sync_agent_folder();
    let mut session = app.agent.chat.get_mut();
    session.chat = Some(chat.unwrap());
    for text in ["问一", "问二"] {
        session.queue_for_test(text);
    }
    assert!(session.send_waiting());
}

pub(in crate::app::agent) fn opened(dir: &Path) -> App {
    let mut app = blank_app(false);
    app.open_folder_now(dir);
    app
}

#[test]
fn an_agent_keeps_answering_after_its_window_closes_and_comes_back_whole() {
    let dir = tempfile::tempdir().unwrap();
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(opened(dir.path()));
    let b = winc.add_detached(blank_app(false));
    start_two_turns(winc.app(a), dir.path());
    let id = winc.app(a).agent.chat.get().id;
    winc.app(a).agent.view.input.set_text("写到一半");
    winc.settle_for_test();

    winc.app(a).request_close_window();
    winc.settle_for_test();
    assert_eq!(winc.keys(), [b], "关窗口不用问");
    let hub = |winc: &mut Winc| winc.app(b).link.shared.agents.borrow().active();
    assert_eq!(hub(&mut winc), 1);

    // 没有窗口时两轮都答完：排队的第二条也发了出去。
    let start = Instant::now();
    while hub(&mut winc) > 0 {
        assert!(start.elapsed() < Duration::from_secs(30), "没有答完");
        std::thread::sleep(Duration::from_millis(50));
        winc.agent_session_for_test(id);
    }

    // 再打开这个目录：同一段会话，内容和草稿都在，进程也还是那一个。
    winc.app(b).open_folder_now(dir.path());
    winc.app(b).sync_agent_folder();
    let app = winc.app(b);
    assert_eq!(app.agent.chat.get().id, id);
    let talk = [
        (EntryKind::User, "问一"),
        (EntryKind::Agent, "one"),
        (EntryKind::User, "问二"),
        (EntryKind::Agent, "two"),
    ];
    assert_eq!(
        says(&app.agent.chat.get()),
        talk.map(|(k, t)| (k, t.to_owned()))
    );
    assert_eq!(app.agent.view.input.text(), "写到一半");
    assert!(app.agent.chat.get().chat.is_some());
    app.stop_agent_session();
}

#[test]
fn closing_the_tab_does_not_stop_the_agent_until_it_has_been_idle_for_long() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path());
    app.show_agent_chat_tab();
    start_two_turns(&mut app, dir.path());
    app.close_agent_chat_tab();
    let now = Instant::now();
    assert_eq!(app.rest_agent(now + IDLE * 2), None);
    assert!(app.agent.chat.get().chat.is_some(), "还在回答");

    // 答完了：从这时起闲够 `IDLE` 才结束，其间打开标签就重新算。
    let start = Instant::now();
    while app.agent.chat.get().busy() {
        assert!(start.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(50));
        app.poll_agent_chat();
    }
    assert_eq!(app.rest_agent(now), Some(now + IDLE));
    app.agent.view.open = true;
    assert_eq!(app.rest_agent(now + IDLE), None);
    app.agent.view.open = false;
    let later = now + IDLE;
    assert_eq!(app.rest_agent(later), Some(later + IDLE));
    assert!(app.agent.chat.get().chat.is_some());
    assert_eq!(app.rest_agent(later + IDLE), None);
    assert!(app.agent.chat.get().chat.is_none());
    assert!(!app.agent.chat.get().entries.is_empty(), "对话留着");
}

#[test]
fn a_background_task_keeps_the_agent_running_and_counts_when_quitting() {
    use alula_agent::chat::{Background, BackgroundEnd, BackgroundKind};
    let dir = tempfile::tempdir().unwrap();
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(opened(dir.path()));
    let b = winc.add_detached(blank_app(false));
    let app = winc.app(a);
    app.show_agent_chat_tab();
    start_two_turns(app, dir.path());
    let start = Instant::now();
    while app.agent.chat.get().busy() {
        assert!(start.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(50));
        app.poll_agent_chat();
    }
    app.agent
        .chat
        .get_mut()
        .apply(Event::Background(Background::Started {
            id: "b".into(),
            kind: BackgroundKind::Command,
            title: "Dev server".into(),
            command: "npm run dev".into(),
            ran: Duration::ZERO,
        }));
    let id = app.agent.chat.get().id;
    winc.settle_for_test();
    assert_eq!(winc.app(b).agents_to_interrupt(), 1);
    #[cfg(not(target_os = "macos"))]
    {
        use alula_host::host::Shell;
        use alula_remote::desktop::Action;
        for action in [Action::Prepare("1".into()), Action::Restart("1".into())] {
            assert_eq!(winc.desktop_update(action).state, "busy");
            assert!(!winc.app(b).closing.quit_requested);
        }
    }

    // 关掉窗口，会话停放起来：进程留着，照样收到结束的消息。
    winc.app(a).request_close_window();
    winc.settle_for_test();
    let now = Instant::now();
    let shared = winc.app(b).link.shared.clone();
    let mut hub = shared.agents.borrow_mut();
    assert_eq!((hub.active(), hub.rest(now)), (1, None));
    assert_eq!(hub.rest(now + IDLE * 5), None);
    let session = hub.parked_mut().find(|s| s.id == id).unwrap();
    assert!(session.chat.is_some());
    session.apply(Event::Background(Background::Ended {
        id: "b".into(),
        end: BackgroundEnd::Done,
        exit: Some(0),
        error: None,
        took: None,
        output: None,
    }));
    assert_eq!(session.background.finished().count(), 1);
    // 从跑完时起才算闲着。
    assert_eq!((hub.active(), hub.rest(now)), (0, Some(now + IDLE)));
    assert_eq!(hub.rest(now + IDLE), None);
    let session = hub.parked().find(|s| s.id == id).unwrap();
    assert!(session.chat.is_none());
}

#[test]
fn switching_folders_switches_the_conversation_and_back() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = opened(one.path());
    app.sync_agent_folder();
    app.agent.chat.get_mut().backend = Backend::Codex;
    app.agent
        .chat
        .get_mut()
        .push_for_test(EntryKind::User, "在一里问的");
    app.agent.view.input.set_text("草稿一");
    let id = app.agent.chat.get().id;

    app.open_folder_now(two.path());
    app.sync_agent_folder();
    assert!(app.agent.chat.get().entries.is_empty() && app.agent.view.input.text().is_empty());
    assert_eq!(
        app.agent.chat.get().backend,
        Backend::Codex,
        "选的 Agent 不变"
    );
    assert!(winc_editor::same_folder(
        &app.agent.chat.get().dir,
        two.path()
    ));
    app.agent.view.input.set_text("草稿二");

    app.open_folder_now(one.path());
    app.sync_agent_folder();
    assert_eq!(app.agent.chat.get().id, id);
    assert_eq!(app.agent.chat.get().entries.len(), 1);
    assert_eq!(app.agent.view.input.text(), "草稿一");

    // 只有草稿、没说过话的也留着。
    app.open_folder_now(two.path());
    app.sync_agent_folder();
    assert_eq!(app.agent.view.input.text(), "草稿二");
}

#[test]
fn quitting_counts_every_unfinished_agent_and_asks_only_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(opened(dir.path()));
    let b = winc.add_detached(blank_app(false));
    assert!(!winc.app(a).asks_before_quit());
    winc.app(a).sync_agent_folder();
    winc.app(a).agent.chat.get_mut().apply(Event::TurnStarted);
    winc.settle_for_test();
    assert!(winc.app(b).asks_before_quit(), "哪个窗口退出都要问");
    assert_eq!(winc.app(b).agents_to_interrupt(), 1);

    // 停放起来、在等审批的也算。
    winc.app(a)
        .agent
        .chat
        .get_mut()
        .apply(Event::Approval(Approval {
            id: winc_config::Json::Number(1.0),
            what: ApprovalKind::Tool {
                name: "Bash".into(),
                detail: String::new(),
            },
            remember: Remember::No,
            decisions: vec![Decision::Allow, Decision::Deny],
        }));
    winc.app(a).request_close_window();
    winc.settle_for_test();
    assert_eq!(winc.app(b).agents_to_interrupt(), 1);

    // 一个窗口问过以后，请别的窗口退出时不再问；取消了退出，下次照样问。
    winc.app(b)
        .link
        .shared
        .agents
        .borrow_mut()
        .set_quitting(true);
    assert_eq!(winc.app(b).agents_to_interrupt(), 0);
    winc.app(b)
        .link
        .shared
        .agents
        .borrow_mut()
        .set_quitting(false);
    winc.app(b).closing.confirming = Some(CloseRequest::Quit);
    winc.app(b).agent_quit_confirmed(false);
    assert!(!winc.app(b).closing.quit_requested);
    winc.app(b).closing.confirming = Some(CloseRequest::Quit);
    winc.app(b).agent_quit_confirmed(true);
    assert!(winc.app(b).closing.quit_requested);
}
