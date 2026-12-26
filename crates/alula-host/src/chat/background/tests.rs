#![allow(
    clippy::disallowed_methods,
    reason = "只访问本机：输出文件在临时目录里"
)]

use super::*;
use alula_agent::chat::{Event, ToolAction, ToolOutcome};

fn start(id: &str, title: &str, command: &str) -> Event {
    Event::Background(Background::Started {
        id: id.into(),
        kind: BackgroundKind::Command,
        title: title.into(),
        command: command.into(),
        ran: Duration::from_secs(5),
    })
}

fn end(id: &str, end: BackgroundEnd, exit: Option<i64>) -> Event {
    Event::Background(Background::Ended {
        id: id.into(),
        end,
        exit,
        error: None,
        took: Some(Duration::from_secs(9)),
        output: None,
    })
}

fn turn_done() -> Event {
    Event::TurnDone {
        status: "completed".into(),
        error: None,
    }
}

fn keys(chat: &Session) -> (Vec<u64>, Vec<u64>) {
    let tasks = &chat.background;
    (
        tasks.running().map(|t| t.key).collect(),
        tasks.finished().map(|t| t.key).collect(),
    )
}

#[test]
fn tasks_move_from_running_to_finished_and_the_strip_counts_them() {
    let mut chat = Session::default();
    assert!(chat.strip_items().is_empty());
    chat.apply(start("a", "Dev server", "npm run dev"));
    chat.apply(start("b", "", "cargo  build\n--release"));
    assert_eq!(chat.strip_items(), [super::super::Strip::Background]);
    let label = chat.strip_label(super::super::Strip::Background);
    assert!(label.contains('2'), "{label}");
    let titles: Vec<_> = (chat.background.running())
        .map(|t| t.title.as_str())
        .collect();
    assert_eq!(titles, ["Dev server", "cargo build --release"]);
    let first = chat.background.running().next().unwrap();
    assert!(first.elapsed(Instant::now()) >= Duration::from_secs(5));

    chat.apply(end("b", BackgroundEnd::Failed, Some(3)));
    chat.apply(turn_done());
    assert_eq!(keys(&chat), (vec![1], vec![2]), "一轮结束不影响后台的");
    let b = chat.background.get(2).unwrap();
    assert_eq!((b.state, b.exit), (BackgroundState::Failed, Some(3)));
    assert_eq!(b.elapsed(Instant::now()), Duration::from_secs(9));
    assert!(b.result().unwrap().contains('3'));

    chat.clear_background();
    assert_eq!(keys(&chat), (vec![1], vec![]));
    chat.apply(end("a", BackgroundEnd::Done, None));
    chat.apply(end("a", BackgroundEnd::Unknown, None));
    let a = chat.background.get(1).unwrap();
    assert_eq!((a.state, a.result()), (BackgroundState::Done, None));
    chat.clear_background();
    assert!(chat.strip_items().is_empty());
}

#[test]
fn background_agents_count_as_work_but_are_not_listed_twice() {
    let mut chat = Session::default();
    chat.apply(Event::Background(Background::Started {
        id: "k".into(),
        kind: BackgroundKind::Agent,
        title: "查".into(),
        command: String::new(),
        ran: Duration::ZERO,
    }));
    assert!(chat.background.is_empty() && chat.background_running());
    assert!(chat.has_work() && !chat.active());
    chat.apply(end("k", BackgroundEnd::Done, None));
    assert!(!chat.has_work());
}

#[test]
fn a_process_that_ends_leaves_its_tasks_interrupted() {
    let mut chat = Session::default();
    chat.apply(start("a", "x", "x"));
    chat.apply(Event::Exited(None));
    let task = chat.background.finished().next().unwrap();
    assert_eq!(task.state, BackgroundState::Interrupted);
    assert!(task.result().is_some());
    assert!(!chat.has_work());
}

#[test]
fn stopping_reports_when_it_could_not_and_a_stopped_command_did_not_fail() {
    let mut chat = Session::default();
    chat.apply(start("a", "x", "x"));
    assert!(!chat.stop_background(1), "没有进程，发不出去");
    assert!(chat.background.get(1).unwrap().stop_error.is_some());
    assert!(!chat.stop_background(7));

    chat.background.by_id("a").unwrap().stopping = true;
    let failed = Background::StopFailed {
        id: "a".into(),
        error: Some("No such task".into()),
    };
    chat.apply(Event::Background(failed));
    let task = chat.background.get(1).unwrap();
    assert!(task.running() && !task.stopping);
    assert!(task.stop_error.as_ref().unwrap().contains("No such task"));

    chat.background.by_id("a").unwrap().stopping = true;
    chat.apply(end("a", BackgroundEnd::Failed, Some(-1)));
    let task = chat.background.get(1).unwrap();
    assert_eq!(task.state, BackgroundState::Stopped);
    assert_eq!(task.stop_error, None);
}

#[test]
fn a_command_left_in_the_background_keeps_its_place_in_the_talk() {
    let mut chat = Session::default();
    let command = |outcome| Event::ToolActivity {
        id: "c".into(),
        action: ToolAction::Command("npm run dev".into()),
        outcome,
    };
    let delta = |text: &str| Event::CommandDelta {
        id: "c".into(),
        delta: text.into(),
    };
    chat.apply(Event::TurnStarted);
    chat.apply(command(None));
    chat.apply(delta("tick\r\n"));
    chat.apply(start("c", "", "npm run dev"));
    chat.apply(turn_done());
    let tool = |chat: &Session| chat.entries[0].tool.clone().unwrap();
    assert_eq!(tool(&chat).result, t!("agent-chat-running"), "不算中断");
    chat.apply(delta("tock\r\n"));
    chat.refresh_background(1, Instant::now(), None);
    assert_eq!(chat.background.get(1).unwrap().output.text, "tick\ntock");
    chat.apply(command(Some(ToolOutcome {
        exit: Some(0),
        status: "completed".into(),
        output: "tick\ntock".into(),
    })));
    assert!(tool(&chat).ok && tool(&chat).detail.ends_with("tock"));
    let tools = chat.entries.iter().filter(|e| e.tool.is_some()).count();
    assert_eq!(tools, 1);

    // 没说一声就没有了的，工具块也不能一直写着运行中。
    let mut chat = Session::default();
    chat.apply(command(None));
    chat.apply(start("c", "", "npm run dev"));
    chat.apply(turn_done());
    chat.apply(end("c", BackgroundEnd::Unknown, None));
    assert_eq!(tool(&chat).result, t!("agent-chat-interrupted"));
}

#[test]
fn the_output_file_is_read_while_someone_watches_and_once_more_at_the_end() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.output");
    std::fs::write(&file, "one\n").unwrap();
    let mut chat = Session::default();
    chat.apply(start("a", "x", "x"));
    let output = Background::Output {
        id: "a".into(),
        file: file.clone(),
    };
    chat.apply(Event::Background(output));
    let text = |chat: &Session| chat.background.get(1).unwrap().output.text.clone();
    assert_eq!(text(&chat), "", "没人看时不读");
    let now = Instant::now();
    chat.refresh_background(1, now, None);
    assert_eq!(text(&chat), "one");
    std::fs::write(&file, "one\ntwo\n").unwrap();
    chat.refresh_background(1, now, None);
    assert_eq!(text(&chat), "one", "刚读过");
    chat.refresh_background(1, now + READ_EVERY, None);
    assert_eq!(text(&chat), "one\ntwo");
    std::fs::write(&file, "one\ntwo\nthree\n").unwrap();
    chat.apply(end("a", BackgroundEnd::Done, None));
    chat.refresh_background(1, now + READ_EVERY, None);
    assert_eq!(text(&chat), "one\ntwo\nthree");
    std::fs::remove_file(&file).unwrap();
    chat.refresh_background(1, now + READ_EVERY * 9, None);
    assert_eq!(text(&chat), "one\ntwo\nthree");
}

#[test]
fn the_file_is_read_off_the_calling_thread() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.output");
    std::fs::write(&file, "one\n").unwrap();
    let mut chat = Session::default();
    chat.apply(start("a", "x", "x"));
    let id = "a".into();
    chat.apply(Event::Background(Background::Output { id, file }));
    let (send, woken) = mpsc::channel();
    let here = std::thread::current().id();
    let waker = Waker::new(move |id| {
        let _ = send.send((id, std::thread::current().id()));
    });
    chat.refresh_background(1, Instant::now(), Some(&waker));
    let (id, thread) = woken.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(id, chat.id);
    assert_ne!(thread, here);
    chat.refresh_background(1, Instant::now(), Some(&waker));
    assert_eq!(chat.background.get(1).unwrap().output.text, "one");
}

#[test]
fn only_the_latest_finished_tasks_are_kept() {
    let mut chat = Session::default();
    chat.apply(start("run", "x", "x"));
    for i in 0..KEPT + 3 {
        let id = format!("t{i}");
        chat.apply(start(&id, "x", "x"));
        chat.apply(end(&id, BackgroundEnd::Done, None));
    }
    let (running, finished) = keys(&chat);
    assert_eq!((running.len(), finished.len()), (1, KEPT));
    assert_eq!(finished[0], KEPT as u64 + 4, "新的在前");
}
