//! 会话在窗口和进程之间交接。进程那几条用一个假的 `claude`：按固定的时刻送出两轮回答。

use super::*;
use crate::app::agent::chat::EntryKind;
use crate::app::snapshot::blank_app;
use crate::winc::Winc;
use winc_agent::chat::{
    Approval, ApprovalKind, Backend, Chat, Decision, Event, Remember, Settings,
};

/// 在目录 `dir` 里放一个假的 `claude`：启动约 1 秒后答「one」，再过约 2 秒答「two」，然后一直不退出。
pub(in crate::app::agent) fn fake_claude(dir: &Path) -> PathBuf {
    let text = |text: &str| {
        format!(
            r#"{{"type":"stream_event","event":{{"type":"content_block_start","content_block":{{"type":"text"}}}}}}
{{"type":"stream_event","event":{{"type":"content_block_delta","delta":{{"type":"text_delta","text":"{text}"}}}}}}
{{"type":"stream_event","event":{{"type":"content_block_stop"}}}}
{{"type":"result","subtype":"success","is_error":false}}"#
        )
    };
    let echo = |lines: String| -> String {
        let line = |l: &str| match cfg!(windows) {
            true => format!("echo {l}\r\n"),
            false => format!("echo '{l}'\n"),
        };
        lines.lines().map(line).collect()
    };
    let wait = |seconds: u32| match cfg!(windows) {
        true => format!("ping -n {} 127.0.0.1 >nul\r\n", seconds + 1),
        false => format!("sleep {seconds}\n"),
    };
    let head = match cfg!(windows) {
        true => "@echo off\r\n",
        false => "#!/bin/sh\n",
    };
    let script = [
        head.to_owned(),
        wait(1),
        echo(text("one")),
        wait(2),
        echo(text("two")),
        wait(60),
    ];
    let file = dir.join(if cfg!(windows) {
        "claude.cmd"
    } else {
        "claude"
    });
    std::fs::write(&file, script.concat()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    file
}

/// 让窗口的会话接上假的 `claude`，排好两条消息，第一条已经发出。
pub(in crate::app::agent) fn start_two_turns(app: &mut App, dir: &Path) {
    let program = fake_claude(dir);
    let settings = Settings::default();
    let chat = Chat::start(Backend::Claude, dir, &settings, None, Some(&program), || {});
    app.sync_agent_folder();
    let session = &mut app.agent.chat;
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

pub(in crate::app::agent) fn says(session: &Session) -> Vec<(EntryKind, String)> {
    (session.entries.iter())
        .filter(|e| matches!(e.kind, EntryKind::User | EntryKind::Agent))
        .map(|e| (e.kind, e.text.clone()))
        .collect()
}

#[test]
fn an_agent_keeps_answering_after_its_window_closes_and_comes_back_whole() {
    let dir = tempfile::tempdir().unwrap();
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(opened(dir.path()));
    let b = winc.add_detached(blank_app(false));
    start_two_turns(winc.app(a), dir.path());
    let id = winc.app(a).agent.chat.id;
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
    assert_eq!(app.agent.chat.id, id);
    let talk = [
        (EntryKind::User, "问一"),
        (EntryKind::Agent, "one"),
        (EntryKind::User, "问二"),
        (EntryKind::Agent, "two"),
    ];
    assert_eq!(says(&app.agent.chat), talk.map(|(k, t)| (k, t.to_owned())));
    assert_eq!(app.agent.view.input.text(), "写到一半");
    assert!(app.agent.chat.chat.is_some());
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
    assert!(app.agent.chat.chat.is_some(), "还在回答");

    // 答完了：从这时起闲够 `IDLE` 才结束，其间打开标签就重新算。
    let start = Instant::now();
    while app.agent.chat.busy() {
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
    assert!(app.agent.chat.chat.is_some());
    assert_eq!(app.rest_agent(later + IDLE), None);
    assert!(app.agent.chat.chat.is_none());
    assert!(!app.agent.chat.entries.is_empty(), "对话留着");
}

#[test]
fn switching_folders_switches_the_conversation_and_back() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = opened(one.path());
    app.sync_agent_folder();
    app.agent.chat.backend = Backend::Codex;
    app.agent.chat.push_for_test(EntryKind::User, "在一里问的");
    app.agent.view.input.set_text("草稿一");
    let id = app.agent.chat.id;

    app.open_folder_now(two.path());
    app.sync_agent_folder();
    assert!(app.agent.chat.entries.is_empty() && app.agent.view.input.text().is_empty());
    assert_eq!(app.agent.chat.backend, Backend::Codex, "选的 Agent 不变");
    assert!(winc_editor::same_folder(&app.agent.chat.dir, two.path()));
    app.agent.view.input.set_text("草稿二");

    app.open_folder_now(one.path());
    app.sync_agent_folder();
    assert_eq!(app.agent.chat.id, id);
    assert_eq!(app.agent.chat.entries.len(), 1);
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
    winc.app(a).agent.chat.apply(Event::TurnStarted);
    winc.settle_for_test();
    assert!(winc.app(b).asks_before_quit(), "哪个窗口退出都要问");
    assert_eq!(winc.app(b).agents_to_interrupt(), 1);

    // 停放起来、在等审批的也算。
    winc.app(a).agent.chat.apply(Event::Approval(Approval {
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

#[test]
fn a_parked_session_speaks_up_when_it_needs_the_user() {
    let mut hub = AgentHub::default();
    let mut session = Session::default();
    session.dir = PathBuf::from("F:/no-such/app");
    let id = session.id;
    hub.park(Session::default());
    assert!(hub.parked.is_empty(), "空白的不留");
    session.apply(Event::TurnStarted);
    hub.park(session);
    assert_eq!(hub.poll(id), Some(None), "没有新情况");
    assert_eq!(hub.poll(u64::MAX), None, "不在这里");
    assert_eq!(hub.active(), 1);
    assert!(hub.take(Path::new("F:/no-such/other")).is_none());
    assert_eq!(hub.take(Path::new("F:/no-such/app")).unwrap().id, id);
}
