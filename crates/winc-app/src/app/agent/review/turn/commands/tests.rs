//! 在临时目录里走完一轮：开始、像命令那样直接改磁盘、结束，看改动记成什么样、能不能丢弃。

use super::*;
use crate::app::App;
use crate::app::agent::AgentEvent;
use crate::app::agent::chat::ChatHit;
use crate::app::agent::chat::Session;
use crate::app::agent::hub::tests::opened;
use crate::app::snapshot::shoot_if_asked;
use alula_agent::chat::Event;
use alula_agent::chat::FileChange;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, mpsc};
use std::time::Duration;
use std::time::Instant;
use winc_core::Lines;
use winc_editor::git::Git;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?} {out:?}");
}

/// 一个有一次提交的仓库。
fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path();
    git(at, &["init", "-q", "-b", "main"]);
    git(at, &["config", "core.autocrlf", "false"]);
    fs::create_dir(at.join("src")).unwrap();
    for (name, text) in [
        ("a.txt", "one\ntwo\nthree\n"),
        ("b.txt", "b\n"),
        ("src/old.txt", "1\n2\n3\n4\n"),
        (".gitignore", "*.log\n"),
    ] {
        fs::write(at.join(name), text).unwrap();
    }
    git(at, &["add", "-A"]);
    git(at, &["commit", "-q", "-m", "c"]);
    dir
}

fn open(dir: &Path) -> App {
    let mut app = opened(dir);
    app.sync_agent_folder();
    app.config.agent_enabled = Some(true);
    app.agent.chat.get_mut().saved_loaded = true;
    connect(&mut app.agent.chat.get_mut());
    app
}

/// 像启动了进程一样，用系统里的 `git`。
fn connect(chat: &mut Session) {
    let _ = chat.commands_watch.share(Box::new(|| {}));
    let find = || Git::find(&winc_editor::shell::Shell::default()).ok();
    chat.commands_watch.git = Some(Arc::new(find));
}

/// 开始一轮，等后台记好样子。
fn begin(chat: &mut Session) {
    std::thread::sleep(Duration::from_millis(30));
    chat.apply(Event::TurnStarted);
    let running = chat.commands_watch.running.as_mut().unwrap();
    let ready = running.ready.recv_timeout(Duration::from_secs(20)).unwrap();
    // 看过以后放回去，`end` 还要用。
    let (send, again) = mpsc::channel();
    send.send(ready).unwrap();
    running.ready = again;
    std::thread::sleep(Duration::from_millis(30));
}

fn command() -> Event {
    Event::CommandDone {
        command: "sed -i s/two/TWO/ a.txt".into(),
        exit: Some(0),
        status: "completed".into(),
        output: String::new(),
    }
}

/// 结束这一轮，等后台比较完。
fn finish(app: &mut App) {
    app.agent.chat.get_mut().apply(Event::TurnDone {
        status: "completed".into(),
        error: None,
    });
    let until = Instant::now() + Duration::from_secs(20);
    while !app.agent.chat.get().commands_watch.reports.is_empty() {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
        app.poll_agent_chat();
    }
}

/// 一轮里只有一条命令，它做的事是 `work`。
fn turn(app: &mut App, work: impl FnOnce()) {
    begin(&mut app.agent.chat.get_mut());
    work();
    app.agent.chat.get_mut().apply(command());
    finish(app);
}

/// 改动列表：名字、加了几行、删了几行。
fn listed(app: &App) -> Vec<(String, usize, usize)> {
    let chat = app.agent.chat.get();
    (chat.changes.iter())
        .map(|c| {
            let name = chat.display_path(&c.path).replace('\\', "/");
            (name, c.added, c.deleted)
        })
        .collect()
}

fn index(app: &App, name: &str) -> usize {
    listed(app).iter().position(|(n, ..)| n == name).unwrap()
}

fn status(app: &App) -> String {
    app.status_text().unwrap_or_default().into_owned()
}

#[test]
fn command_edits_show_up_everywhere_the_turn_is_shown() {
    let dir = repo();
    let at = dir.path();
    let mut app = open(at);
    turn(&mut app, || {
        fs::write(at.join("a.txt"), "one\nTWO\nthree\n").unwrap();
        fs::remove_file(at.join("b.txt")).unwrap();
        fs::write(at.join("new.txt"), "new\n").unwrap();
        fs::write(at.join("x.log"), "ignored\n").unwrap();
        git(at, &["mv", "src/old.txt", "src/moved.txt"]);
        fs::write(at.join("src/moved.txt"), "1\n2\nTHREE\n4\n").unwrap();
    });
    assert_eq!(
        listed(&app),
        [
            ("a.txt".into(), 1, 1),
            ("b.txt".into(), 0, 1),
            ("new.txt".into(), 1, 0),
            ("src/moved.txt".into(), 4, 0),
            ("src/old.txt".into(), 0, 4),
        ]
    );
    app.show_agent_chat_tab();
    app.press_agent_chat(ChatHit::Strip(crate::app::agent::chat::Strip::Changes));
    shoot_if_asked(&mut app, "agent-command-changes");

    // 「查看本轮改动」：改名的并成一段，只看变了的行。
    app.press_agent_chat(ChatHit::TurnDiff);
    shoot_if_asked(&mut app, "agent-command-turn");
    let sections: Vec<_> = (app.combined_tab().unwrap().sections.iter())
        .map(|s| {
            let name = winc_editor::display_name(&s.path).into_owned();
            (name, s.stats(), app.agent_turn_note(&s.path).unwrap())
        })
        .collect();
    let guess = "可能由命令改动";
    assert_eq!(
        sections,
        [
            ("a.txt".into(), Some((1, 1)), guess),
            ("b.txt".into(), Some((0, 1)), guess),
            ("new.txt".into(), Some((1, 0)), guess),
            (
                "moved.txt".into(),
                Some((1, 1)),
                "原名 old.txt · 可能由命令改动"
            ),
        ]
    );

    // 行标记和上一处、下一处。
    app.open_path(&at.join("a.txt"));
    app.agent_chat_tick();
    shoot_if_asked(&mut app, "agent-command-marks");
    let id = app.editor.active().unwrap().id;
    assert_eq!(app.agent_line_marks(id), std::slice::from_ref(&(1..2)));
    assert!(app.agent_marks_guessed(id));
    app.select(0, 0);
    let mut seen = Vec::new();
    for _ in 0..3 {
        app.step_agent_change(true);
        let doc = app.editor.active().unwrap();
        let line = doc.text().line_of(doc.selection.head);
        seen.push((doc.name().into_owned(), line));
    }
    assert_eq!(
        seen,
        [
            ("a.txt".into(), 1),
            ("new.txt".into(), 0),
            ("moved.txt".into(), 2)
        ]
    );
}

#[test]
fn a_file_the_edit_tool_reported_is_not_counted_twice() {
    let dir = repo();
    let path = dir.path().join("a.txt");
    let mut app = open(dir.path());
    let edit = |before: &str, after: &str| {
        fs::write(&path, after).unwrap();
        Event::Files(vec![FileChange {
            path: path.display().to_string(),
            kind: "update".into(),
            diff: String::new(),
            original: Some(before.into()),
            written: Some(after.into()),
        }])
    };
    // 只有编辑工具改过：和以前一样，不标「可能」。
    begin(&mut app.agent.chat.get_mut());
    let event = edit("one\ntwo\nthree\n", "one\nTWO\nthree\n");
    app.agent.chat.get_mut().apply(event);
    finish(&mut app);
    assert_eq!(app.agent.chat.get().turn.files.len(), 1);
    assert_eq!(app.agent.chat.get().turn.files[0].guess, Guess::None);

    // 命令先改、编辑工具再改、命令又格式化一遍：一个文件，原文是这一轮开始时的。
    begin(&mut app.agent.chat.get_mut());
    fs::write(&path, "ONE\nTWO\nthree\n").unwrap();
    app.agent.chat.get_mut().apply(command());
    let event = edit("ONE\nTWO\nthree\n", "ONE\nTWO\n three\n");
    app.agent.chat.get_mut().apply(event);
    fs::write(&path, "ONE\nTWO\nTHREE\n").unwrap();
    app.agent.chat.get_mut().apply(command());
    finish(&mut app);
    let files = &app.agent.chat.get().turn.files;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].guess, Guess::Part);
    assert_eq!(files[0].original.as_deref(), Some("one\nTWO\nthree\n"));
    assert_eq!(files[0].marks("ONE\nTWO\nTHREE\n"), [0..1, 2..3]);
    assert_eq!(listed(&app), [("a.txt".into(), 3, 3)], "会话开始时算起");
}

#[test]
fn work_from_before_the_turn_survives_a_discard() {
    let dir = repo();
    let at = dir.path();
    let mut app = open(at);
    fs::write(at.join("a.txt"), "mine\ntwo\nthree\n").unwrap();
    fs::write(at.join("draft.txt"), "draft\n").unwrap();
    turn(&mut app, || {
        fs::write(at.join("a.txt"), "mine\nTWO\nthree\n").unwrap();
        fs::remove_file(at.join("draft.txt")).unwrap();
        fs::write(at.join("new.txt"), "new\n").unwrap();
    });
    // 「全部丢弃」不碰说不准的文件。
    app.discard_all_for_test();
    assert_eq!(listed(&app).len(), 3);
    assert!(status(&app).contains('3'), "{}", status(&app));
    // 单独丢弃要先答应，答应以后回到这一轮开始时，不是回到上次提交。
    let id = app.agent.chat.get().id;
    for name in ["a.txt", "draft.txt", "new.txt"] {
        app.press_agent_chat(ChatHit::Discard(index(&app, name)));
        assert_eq!(listed(&app).iter().filter(|(n, ..)| n == name).count(), 1);
        let path = app.agent.chat.get().changes[index(&app, name)].path.clone();
        app.agent_event(AgentEvent::DiscardGuess(id, path));
    }
    assert!(listed(&app).is_empty(), "{}", status(&app));
    let read = |name: &str| fs::read_to_string(at.join(name)).unwrap();
    assert_eq!(read("a.txt"), "mine\ntwo\nthree\n");
    assert_eq!(read("draft.txt"), "draft\n");
    assert!(!at.join("new.txt").exists());
}

#[test]
fn a_file_changed_after_the_turn_is_not_discarded() {
    let dir = repo();
    let at = dir.path();
    let mut app = open(at);
    turn(&mut app, || {
        fs::write(at.join("a.txt"), "agent\n").unwrap();
        fs::write(at.join("new.txt"), "new\n").unwrap();
    });
    let id = app.agent.chat.get().id;
    for name in ["a.txt", "new.txt"] {
        fs::write(at.join(name), "mine\n").unwrap();
        app.agent_event(AgentEvent::DiscardGuess(id, at.join(name)));
        assert_eq!(fs::read_to_string(at.join(name)).unwrap(), "mine\n");
        assert!(status(&app).contains(name), "{}", status(&app));
    }
    assert_eq!(listed(&app).len(), 2);
}

#[test]
fn what_the_user_saves_during_the_turn_is_not_the_agents() {
    let dir = repo();
    let at = dir.path();
    let mut app = open(at);
    begin(&mut app.agent.chat.get_mut());
    let save = |app: &mut App, name: &str| {
        app.open_path(&at.join(name));
        app.select(0, 0);
        app.run(winc_editor::Command::Insert("mine\n".into()));
        app.editor.active_mut().unwrap().save().unwrap();
    };
    // 只有用户改过的不列。
    save(&mut app, "b.txt");
    // 用户改过、命令也改过：列出来，但不许丢弃。
    save(&mut app, "a.txt");
    fs::write(at.join("a.txt"), "mine\none\nTWO\nthree\n").unwrap();
    app.agent.chat.get_mut().apply(command());
    finish(&mut app);
    assert_eq!(listed(&app), [("a.txt".into(), 2, 1)]);
    app.press_agent_chat(ChatHit::Discard(0));
    assert!(status(&app).contains("a.txt"), "{}", status(&app));
    let id = app.agent.chat.get().id;
    app.agent_event(AgentEvent::DiscardGuess(id, at.join("a.txt")));
    let now = fs::read_to_string(at.join("a.txt")).unwrap();
    assert_eq!(now, "mine\none\nTWO\nthree\n");
}

#[test]
fn another_session_in_the_same_folder_blocks_the_discard() {
    let dir = repo();
    let at = dir.path();
    let mut app = open(at);
    let mut other = Session::default();
    other.dir = at.to_path_buf();
    connect(&mut other);
    begin(&mut app.agent.chat.get_mut());
    begin(&mut other);
    // 另一段会话的编辑工具写的，知道是它的。
    fs::write(at.join("b.txt"), "theirs\n").unwrap();
    other.apply(Event::Files(vec![FileChange {
        path: "b.txt".into(),
        kind: "update".into(),
        diff: String::new(),
        original: Some("b\n".into()),
        written: Some("theirs\n".into()),
    }]));
    // 命令写的，分不清是哪一段会话。
    fs::write(at.join("a.txt"), "whose\n").unwrap();
    app.agent.chat.get_mut().apply(command());
    finish(&mut app);
    assert_eq!(listed(&app), [("a.txt".into(), 1, 3)]);
    assert!(!app.discard_for_test(0));
    assert_eq!(fs::read_to_string(at.join("a.txt")).unwrap(), "whose\n");
}

#[test]
fn a_turn_without_tools_or_with_an_early_tool_adds_nothing() {
    let dir = repo();
    let at = dir.path();
    let mut app = open(at);
    // 只聊天、只读文件：这期间变的不是 Agent 改的。
    begin(&mut app.agent.chat.get_mut());
    fs::write(at.join("a.txt"), "mine\n").unwrap();
    app.agent.chat.get_mut().apply(Event::Step {
        text: "Read a.txt".into(),
        ok: true,
        output: String::new(),
    });
    finish(&mut app);
    assert!(listed(&app).is_empty());
    // 样子还没记好就用了工具：照旧只有编辑工具的改动。
    app.agent.chat.get_mut().apply(Event::TurnStarted);
    app.agent.chat.get_mut().apply(command());
    fs::write(at.join("b.txt"), "agent\n").unwrap();
    finish(&mut app);
    assert!(listed(&app).is_empty());
}

#[test]
fn the_next_turn_does_not_get_the_last_ones_files() {
    let dir = repo();
    let at = dir.path();
    let mut app = open(at);
    turn(&mut app, || {
        fs::write(at.join("a.txt"), "first\n").unwrap();
    });
    turn(&mut app, || {
        fs::write(at.join("b.txt"), "second\n").unwrap();
    });
    let names: Vec<_> = (app.agent.chat.get().turn.files.iter())
        .map(|f| winc_editor::display_name(&f.path).into_owned())
        .collect();
    assert_eq!(names, ["b.txt"]);
    assert_eq!(listed(&app).len(), 2, "改动列表算整段会话的");
    // 两轮接着改同一个文件：丢弃回到第一轮之前。
    turn(&mut app, || {
        fs::write(at.join("a.txt"), "third\n").unwrap();
    });
    let id = app.agent.chat.get().id;
    app.agent_event(AgentEvent::DiscardGuess(id, at.join("a.txt")));
    let now = fs::read_to_string(at.join("a.txt")).unwrap();
    assert_eq!(now, "one\ntwo\nthree\n");
}

#[test]
fn a_folder_outside_git_works_when_it_is_small() {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path();
    fs::write(at.join("a.txt"), "one\n").unwrap();
    let mut app = open(at);
    turn(&mut app, || {
        fs::write(at.join("a.txt"), "two\n").unwrap();
        fs::write(at.join("b.txt"), "new\n").unwrap();
    });
    assert_eq!(
        listed(&app),
        [("a.txt".into(), 1, 1), ("b.txt".into(), 1, 0)]
    );
}

/// 真实的 Agent 用命令改文件，走完整的界面代码，设了 `WINC_SNAPSHOT_DIR` 时留截图。
fn live(backend: alula_agent::chat::Backend) {
    use crate::app::agent::chat::{Strip, use_file_for_test};
    use alula_agent::chat::Decision;

    let dir = repo();
    let at = dir.path();
    fs::write(at.join("notes.txt"), "draft\n").unwrap();
    let kept = tempfile::tempdir().unwrap();
    use_file_for_test(Some(kept.path().join("chat.json")));
    let mut app = open(at);
    app.agent.chat.get_mut().backend = backend;
    // 正式启动路径会自己接上唤醒和 `git`。
    app.agent.chat.get_mut().commands_watch = CommandWatch::default();
    let wake = Box::new(|| {});
    app.agent.chat.get_mut().launch(wake, None, None).unwrap();
    app.agent.chat.get_mut().commands_watch.git = {
        let find = || Git::find(&winc_editor::shell::Shell::default()).ok();
        Some(Arc::new(find))
    };
    app.show_agent_chat_tab();
    app.agent.chat.get_mut().queue_for_test(
        "Use only shell commands, never an edit or patch tool. In this folder: replace two with \
         TWO in a.txt, delete b.txt, run git mv src/old.txt src/moved.txt, create new.txt with \
         one line, append one line to notes.txt, and create x.log. Then stop. Do not commit.",
    );
    let until = Instant::now() + Duration::from_secs(240);
    while app.agent.chat.get().turn_files() == 0 {
        assert!(
            Instant::now() < until && !app.agent.chat.get().flow.failed,
            "{:?}",
            app.agent.chat.get().entries
        );
        app.poll_agent_chat();
        while !app.agent.chat.get().approvals.is_empty() {
            assert!(app.agent.chat.get_mut().approve(Decision::Allow));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("{backend:?}: {:?}", listed(&app));
    app.press_agent_chat(ChatHit::Strip(Strip::Changes));
    app.press_agent_chat(ChatHit::TurnDiff);
    shoot_if_asked(&mut app, &format!("agent-command-live-{backend:?}"));
    app.agent.chat.get_mut().stop();
    use_file_for_test(None);
    let names: Vec<_> = listed(&app).into_iter().map(|(name, ..)| name).collect();
    assert_eq!(
        names,
        [
            "a.txt",
            "b.txt",
            "new.txt",
            "notes.txt",
            "src/moved.txt",
            "src/old.txt"
        ]
    );
    let chat = app.agent.chat.get();
    let notes = (chat.turn.files.iter()).find(|f| f.path.ends_with("notes.txt"));
    assert_eq!(notes.unwrap().original.as_deref(), Some("draft\n"));
}

#[test]
#[ignore = "需要本机已登录的 claude，会用少量额度"]
fn real_claude_commands_are_found() {
    live(alula_agent::chat::Backend::Claude);
}

#[test]
#[ignore = "需要本机已登录的 codex，会用少量额度"]
fn real_codex_commands_are_found() {
    live(alula_agent::chat::Backend::Codex);
}

#[test]
#[ignore = "需要本机已登录的 agy，会用少量额度"]
fn real_antigravity_commands_are_found() {
    live(alula_agent::chat::Backend::Antigravity);
}
