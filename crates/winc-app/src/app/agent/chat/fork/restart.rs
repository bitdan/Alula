//! 续上历史会话、还没问新问题进程就停了：再启动时仍要续上它。用一个假的 `claude` 记下启动参数。

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use winc_agent::chat::{Backend, Event, Input, Past};

use super::super::{Effect, EntryKind, Session};
use crate::app::agent::hub::tests::{opened, says};

/// 在 `dir` 里放一个假的 `claude`：每次启动在 `args.txt` 里记一行参数，然后一直不退出。
fn recording_claude(dir: &Path) -> PathBuf {
    let (name, script) = if cfg!(windows) {
        (
            "claude.cmd",
            "@echo off\r\n>>\"%~dp0args.txt\" echo %*\r\nping -n 61 127.0.0.1 >nul\r\n",
        )
    } else {
        (
            "claude",
            "#!/bin/sh\necho \"$*\" >> \"$(dirname \"$0\")/args.txt\"\nsleep 60\n",
        )
    };
    let file = dir.join(name);
    std::fs::write(&file, script).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    file
}

/// 启动 `chat`，返回这一次（第 `nth` 次）的启动参数。
fn launch(chat: &mut Session, dir: &Path, nth: usize, resume: Option<&str>) -> String {
    let program = recording_claude(dir);
    chat.launch(Box::new(|| {}), Some(program), resume).unwrap();
    let start = Instant::now();
    loop {
        let args = std::fs::read_to_string(dir.join("args.txt")).unwrap_or_default();
        if args.ends_with('\n') && args.lines().count() == nth {
            return args.lines().last().unwrap().to_owned();
        }
        assert!(start.elapsed() < Duration::from_secs(30), "没有启动");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn claude(dir: &Path) -> Session {
    Session {
        backend: Backend::Claude,
        dir: dir.to_path_buf(),
        ..Session::default()
    }
}

fn history() -> Event {
    Event::History(vec![
        Past::User("改登录".into()),
        Past::Assistant("改好了".into()),
    ])
}

fn talk() -> Vec<(EntryKind, String)> {
    vec![
        (EntryKind::User, "改登录".to_owned()),
        (EntryKind::Agent, "改好了".to_owned()),
    ]
}

fn failed(error: &str) -> Event {
    Event::TurnDone {
        status: "failed".into(),
        error: Some(error.into()),
    }
}

#[test]
fn a_resumed_session_that_stops_before_any_question_is_resumed_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut chat = claude(dir.path());
    assert!(launch(&mut chat, dir.path(), 1, Some("X")).contains("--resume X"));
    chat.apply(history());
    // 闲够了：和 `rest` 一样停下。之后每次启动都还是它，历史也只显示一遍。
    for nth in 2..4 {
        chat.stop();
        let args = launch(&mut chat, dir.path(), nth, None);
        assert!(args.contains("--resume X"), "{args}");
        chat.apply(history());
        assert_eq!(says(&chat), talk());
    }
    chat.stop();
}

#[test]
fn a_resumed_session_that_stops_before_its_history_arrives_still_shows_it_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut chat = claude(dir.path());
    launch(&mut chat, dir.path(), 1, Some("X"));
    chat.stop();
    chat.push(EntryKind::Note, "说明");
    let args = launch(&mut chat, dir.path(), 2, None);
    assert!(args.contains("--resume X"), "{args}");
    chat.apply(history());
    chat.apply(history());
    assert_eq!(says(&chat), talk());
    chat.stop();
}

#[test]
fn a_resumed_session_that_exits_unexpectedly_is_kept_unless_it_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let mut chat = claude(dir.path());
    launch(&mut chat, dir.path(), 1, Some("X"));
    chat.apply(history());
    let effects = chat.apply(Event::Exited(Some("exit code 1".into())));
    assert_eq!(effects, [], "会话还在，记录留着");
    let args = launch(&mut chat, dir.path(), 2, None);
    assert!(args.contains("--resume X"), "{args}");

    // 这次会话文件已经不在：没有历史，直接报错退出。忘掉它，再启动就是新的一段。
    chat.apply(failed("No conversation found"));
    let effects = chat.apply(Event::Exited(Some("No conversation found".into())));
    assert_eq!(effects, [Effect::Forget(Backend::Claude, "X".into())]);
    let args = launch(&mut chat, dir.path(), 3, None);
    assert!(!args.contains("--resume"), "{args}");
    chat.stop();
}

#[test]
fn only_a_resumed_session_is_continued_without_a_question() {
    // 预先启动、什么都没问过的：Agent 那边可能没存，不续。
    for backend in [Backend::Claude, Backend::Codex, Backend::Antigravity] {
        let mut chat = Session {
            backend,
            ..Session::default()
        };
        chat.session = Some("warm".into());
        assert_eq!(chat.restart_id(), None);
        // 续上历史会话，还没建立好就停了。
        chat.session = None;
        chat.flow.resume = Some("X".into());
        chat.flow.opening = true;
        chat.stop();
        assert_eq!(chat.restart_id(), Some("X"));
        // 报了新编号以后用新的。
        chat.session = Some("Y".into());
        assert_eq!(chat.restart_id(), Some("Y"));
        chat.side = true;
        assert_eq!(chat.restart_id(), None);
    }
}

#[test]
fn starting_over_never_returns_to_the_resumed_session() {
    let dir = tempfile::tempdir().unwrap();
    let resumed = || {
        let mut app = opened(dir.path());
        app.sync_agent_folder();
        let chat = &mut app.agent.chat;
        chat.saved_loaded = true;
        chat.backend = Backend::Claude;
        chat.flow.resume = Some("X".into());
        chat.apply(history());
        assert_eq!(chat.restart_id(), Some("X"));
        app
    };
    let mut app = resumed();
    app.new_agent_session();
    assert_eq!(app.agent.chat.restart_id(), None, "新会话");
    let mut app = resumed();
    app.new_agent_chat();
    assert_eq!(app.agent.chat.restart_id(), None, "从头开始");
    let mut app = resumed();
    app.agent.chat.flow.failed = true;
    app.retry_agent_open(true);
    assert_eq!(app.agent.chat.restart_id(), None, "续不上，选了新建");
    let mut app = resumed();
    app.switch_agent(Backend::Codex);
    assert_eq!(app.agent.chat.restart_id(), None, "换了 Agent");
}

#[test]
fn a_question_that_failed_before_the_session_was_named_is_not_replaced_by_continue() {
    let mut chat = Session {
        backend: Backend::Claude,
        ..Session::default()
    };
    chat.flow.resume = Some("X".into());
    chat.apply(history());
    chat.queue_for_test("再改一下");
    assert!(chat.send_next(|_, _, _| true));
    chat.apply(failed("boom"));
    chat.stop();
    assert_eq!(chat.restart_id(), Some("X"));
    assert!(!chat.prepare_retry(), "问题不一定进了那段会话");
    let waiting: Vec<Vec<Input>> = (chat.flow.waiting.iter())
        .map(|w| w.input.clone())
        .collect();
    assert_eq!(waiting, [[Input::Text("再改一下".into())]]);
}
