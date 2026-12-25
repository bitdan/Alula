//! 用真实的仓库建手机要的工作树，Agent 是假的。

use crate::app::agent::chat::Session;
use alula_host::chat::remote::Message;
use std::path::Path;
use std::time::{Duration, Instant};
use winc_i18n::t;

use super::*;
use crate::app::App;
use crate::app::agent::chat::EntryKind;
use crate::app::agent::hub::tests::{fake_claude, opened};
use crate::app::agent::tasks::Prepared;
use winc_editor::git;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=Test", "-c", "user.email=t@example.com"])
        .args(["-c", "commit.gpgSign=false"])
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {error}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// 在 `project` 里照手机要的开始，等到准备有了结果。
fn begin(app: &mut App, project: &Path) -> (Session, Prepared) {
    let mut settings = app.agent_settings();
    // 测试的窗口里找不到 `git`，用本机的环境。
    settings.tools.shell = Default::default();
    let tree = app.phone_tree(project, &settings).unwrap();
    let mut session = Session::default();
    session.dir = project.to_path_buf();
    let first = Message {
        sent: Some("sent-1".into()),
        ..Message::plain("Fix login\n细节")
    };
    tree.start(&mut session, first, &settings, None);
    assert!(session.listed(), "手机马上看得到");
    let since = Instant::now();
    loop {
        match session.poll_prep() {
            Prepared::Not => assert!(since.elapsed() < Duration::from_secs(30), "没有等到"),
            done => return (session, done),
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_worktree_starts_from_the_branch_of_the_chosen_folder() {
    let tmp = tempfile::tempdir().unwrap();
    // Windows 上临时目录可能是短文件名，和从链接的工作树里读到的写法不同。
    let real = winc_config::files::canonicalize(tmp.path()).unwrap();
    let repo = real.join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "work"]);
    // 窗口开着别的文件夹。
    let mut app = opened(tmp.path());
    app.config.agent.claude_path = Some(fake_claude(tmp.path()).display().to_string());

    // 还没有提交，建不了：消息和原因留在对话里，也不会改在主目录里做。
    let (mut session, done) = begin(&mut app, &repo);
    assert!(matches!(done, Prepared::Failed(_)), "{done:?}");
    let kinds: Vec<_> = session.entries.iter().map(|e| e.kind).collect();
    assert_eq!(kinds, [EntryKind::User, EntryKind::Error]);
    assert_eq!(session.entries[0].text, "Fix login\n细节");
    let why = &session.entries[1].text;
    assert!(why.contains(t!("agent-task-no-commit")), "{why}");
    assert_eq!(session.entries[0].sent.as_deref(), Some("sent-1"));
    let program = app.agent_program(session.backend);
    let again = session.launch(Box::new(|| {}), program, None);
    assert!(again.is_err(), "目录不在，不能在别处启动");

    std::fs::write(repo.join("a"), "one").unwrap();
    std::fs::create_dir(repo.join("sub")).unwrap();
    std::fs::write(repo.join("sub/b"), "b").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "base"]);
    git(&repo, &["branch", "agent/fix-login"]);
    std::fs::write(repo.join("a"), "没提交").unwrap();
    // 选的是仓库里的子文件夹。
    let (mut session, done) = begin(&mut app, &repo.join("sub"));
    assert_eq!(done, Prepared::Ready, "{:?}", session.entries);
    let task = session.task.clone().unwrap();
    assert_eq!(task.branch, "agent/fix-login-2", "不和已有的重名");
    assert_eq!(task.base, "work");
    assert_eq!(
        git(&session.dir, &["branch", "--show-current"]),
        task.branch
    );
    let copied = std::fs::read_to_string(session.dir.join("a")).unwrap();
    assert_eq!(copied, "one", "没提交的不带过去");
    assert!(session.chat.is_some(), "{:?}", session.entries);
    let asked = (session.entries.iter()).find(|e| e.kind == EntryKind::User);
    assert_eq!(asked.unwrap().sent.as_deref(), Some("sent-1"));
    assert_eq!(session.title().as_deref(), Some("Fix login"));

    // 从链接的工作树里再开一个：基准是它的分支，仓库还是主工作树。
    let (mut second, done) = begin(&mut app, &session.dir.clone());
    assert_eq!(done, Prepared::Ready, "{:?}", second.entries);
    let next = second.task.clone().unwrap();
    assert_eq!((next.base, next.repo), (task.branch, task.repo));
    session.release();
    second.release();
    assert_eq!(git(&repo, &["branch", "--show-current"]), "work");
}

#[test]
fn nothing_is_made_outside_a_repository_or_with_an_unapproved_command() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = opened(tmp.path());
    assert_eq!(
        app.phone_tree(tmp.path(), &app.agent_settings())
            .unwrap_err(),
        NoTree::NotRepository
    );
    git(tmp.path(), &["init", "-q"]);
    assert!(
        app.phone_tree(tmp.path(), &app.agent_settings())
            .unwrap()
            .setup
            .is_none()
    );
    std::fs::create_dir(tmp.path().join(".winc")).unwrap();
    let run = r#"{"configurations":[{"name":"agent-setup","command":"echo hi"}]}"#;
    std::fs::write(tmp.path().join(".winc/run.json"), run).unwrap();
    let refused = app
        .phone_tree(tmp.path(), &app.agent_settings())
        .unwrap_err();
    assert_eq!(refused, NoTree::SetupUnapproved);
    // 在电脑上同意过就能用了。
    let repo = git::project_root(tmp.path()).unwrap();
    let (config, _) = app.unapproved_agent_setup(&repo).unwrap();
    app.approve_agent_setup(&repo, &config);
    assert!(
        app.phone_tree(tmp.path(), &app.agent_settings())
            .unwrap()
            .setup
            .is_some()
    );
}
