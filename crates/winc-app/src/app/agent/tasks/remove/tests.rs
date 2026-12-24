//! 用真实的仓库移除、比较并行任务。

use crate::app::agent::tasks::TaskRow;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use winc_editor::format::Cancel;
use winc_editor::git::Git;
use winc_i18n::t;

use winit::keyboard::{Key, NamedKey};

use crate::app::App;
use crate::app::agent::chat::lead::Worker;
use crate::app::agent::hub::tests::opened;
use crate::app::agent::tasks::{TaskCommand, TaskInfo, TaskState};
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::winc::Winc;

const BRANCH: &str = "agent/fix-login";

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=Test", "-c", "user.email=t@example.com"])
        .args([
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {error}");
    String::from_utf8(out.stdout).unwrap()
}

/// 主仓库、任务的工作树；基准快照里有一处用户没提交的改动。
struct Case {
    _tmp: tempfile::TempDir,
    repo: PathBuf,
    dir: PathBuf,
    base: String,
}

impl Case {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let (repo, dir) = (tmp.path().join("repo"), tmp.path().join("task"));
        std::fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["config", "core.autocrlf", "false"]);
        std::fs::write(repo.join("a"), "one\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-qm", "base"]);
        std::fs::write(repo.join("a"), "没提交过\n").unwrap();
        let tool = Git::find(&Default::default()).unwrap();
        let cancel = Cancel::default();
        let base = tool.snapshot(&repo, &cancel).unwrap();
        tool.add_snapshot_worktree(&repo, &dir, BRANCH, &base, &cancel)
            .unwrap();
        Self {
            _tmp: tmp,
            repo,
            dir,
            base,
        }
    }

    /// 打开着 `root` 的窗口，会话是这个任务，基准记的是 `base`。
    fn open(&self, root: &Path, base: &str) -> (App, TaskRow) {
        let mut app = opened(root);
        app.git.root = Some(root.to_path_buf());
        app.git.status = Some(Default::default());
        app.git.worktrees = Git::find(&Default::default())
            .unwrap()
            .worktrees(&self.repo, &Cancel::default())
            .unwrap();
        app.trash = |path| std::fs::remove_dir_all(path);
        app.sync_agent_folder();
        let task = TaskInfo {
            repo: self.repo.clone(),
            branch: BRANCH.into(),
            base: base.into(),
        };
        let chat = &mut app.agent.chat;
        chat.dir.clone_from(&self.dir);
        chat.links.worker = Some(Box::new(Worker::in_tree_for_test(&self.dir, &task)));
        chat.task = Some(task);
        let row = app.agent_task_row().unwrap();
        app.link.shared.agents.borrow_mut().overview.sessions = vec![row.clone()];
        (app, row)
    }

    fn branch_left(&self) -> bool {
        !git(&self.repo, &["branch", "--list", BRANCH]).is_empty()
    }
}

/// 处理后台的结果，直到 `done`。
fn wait(app: &mut App, what: &str, done: impl Fn(&App) -> bool) {
    let until = Instant::now() + Duration::from_secs(30);
    while !done(app) {
        assert!(Instant::now() < until, "没等到{what}");
        app.poll_branch_ops();
        app.agent_tree_checked();
        app.poll_log();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn ask(app: &mut App, row: &TaskRow) -> String {
    assert!(app.remove_agent_task(row));
    wait(app, "确认框", |app| app.overlays.alert.is_some());
    app.overlays.alert.as_ref().unwrap().detail.clone()
}

fn idle(app: &App) -> bool {
    app.git.branch.running.is_none()
}

#[test]
fn removing_a_task_asks_what_to_do_with_its_branch() {
    // Enter 移除工作树，留下分支。
    let c = Case::new();
    let (mut app, row) = c.open(&c.repo, &c.base);
    let detail = ask(&mut app, &row);
    assert!(detail.contains(&t!("agent-task-remove-unmerged", branch = BRANCH)));
    app.alert_key(&Key::Named(NamedKey::Enter), false);
    wait(&mut app, "移除", |app| idle(app) && !c.dir.exists());
    assert!(c.branch_left());

    // 选了才连分支一起删。
    let c = Case::new();
    let (mut app, row) = c.open(&c.repo, &c.base);
    ask(&mut app, &row);
    app.press_alert_for_test(t!("agent-task-remove-with-branch"));
    wait(&mut app, "移除", |app| idle(app) && !c.dir.exists());
    assert!(!c.branch_left());
}

#[test]
fn a_dirty_task_is_kept_by_default_and_a_changed_branch_survives() {
    let c = Case::new();
    std::fs::write(c.dir.join("new"), "新文件\n").unwrap();
    let (mut app, row) = c.open(&c.repo, &c.base);
    for key in [NamedKey::Enter, NamedKey::Escape] {
        let detail = ask(&mut app, &row);
        let files = t!("git-worktree-untracked-files", count = 1);
        assert!(detail.contains(&t!("git-worktree-remove-uncommitted", files = files)));
        app.alert_key(&Key::Named(key), false);
        assert!(app.overlays.alert.is_none() && idle(&app));
        assert!(c.dir.exists() && c.branch_left());
    }

    // 移到废纸篓失败：分支也不动，下一次移除也不会顺带删掉。
    ask(&mut app, &row);
    app.trash = |_| Err(std::io::Error::other("in use"));
    app.press_alert_for_test(t!("agent-task-remove-with-branch"));
    assert!(idle(&app) && c.dir.exists() && c.branch_left());
    assert!(app.take_agent_tree_branch().is_none());

    // 确认框开着的时候分支变了。
    app.trash = |path| std::fs::remove_dir_all(path);
    ask(&mut app, &row);
    git(&c.dir, &["commit", "-qm", "later", "--allow-empty"]);
    app.press_alert_for_test(t!("agent-task-remove-with-branch"));
    wait(&mut app, "移除", |app| idle(app) && !c.dir.exists());
    assert!(c.branch_left());
}

#[test]
fn a_task_on_another_branch_only_offers_to_keep_the_recorded_one() {
    let c = Case::new();
    git(&c.dir, &["switch", "-qc", "mine"]);
    let (mut app, row) = c.open(&c.repo, &c.base);
    let detail = ask(&mut app, &row);
    let reason = t!("git-snapshot-branch-changed");
    assert!(detail.contains(&t!(
        "agent-task-remove-branch-kept",
        branch = BRANCH,
        reason = reason
    )));
    let alert = app.overlays.alert.as_ref().unwrap();
    assert_eq!(alert.buttons.len(), 2);
}

#[test]
fn an_ordinary_worktree_task_keeps_the_usual_flow() {
    let c = Case::new();
    let (mut app, mut row) = c.open(&c.repo, "main");
    app.agent.chat.links.worker = None;
    row.worker = None;
    assert!(app.remove_agent_task(&row));
    // 没有窗口时沿用原来的流程，直接移除；没合并的分支留着。
    wait(&mut app, "移除", |app| idle(app) && !c.dir.exists());
    assert!(app.overlays.alert.is_none() && c.branch_left());
}

fn compare_item(app: &App, id: u64) -> (TaskCommand, bool) {
    (app.agent_task_menu(id).iter())
        .find_map(|e| match e {
            MenuEntry::Item(
                MenuCommand::AgentTask(c @ (TaskCommand::Compare | TaskCommand::CompareSnapshot)),
                on,
            ) => Some((*c, *on)),
            _ => None,
        })
        .unwrap()
}

#[test]
fn a_parallel_task_is_compared_with_its_base_snapshot() {
    let c = Case::new();
    // 执行者不提交：改动和新文件都要看得到，基准里用户自己的改动不算。
    std::fs::write(c.dir.join("a"), "任务改的\n").unwrap();
    std::fs::write(c.dir.join("new"), "新文件\n").unwrap();
    let (mut app, row) = c.open(&c.dir, &c.base);
    assert_eq!(row.state, TaskState::Idle);
    assert_eq!(
        compare_item(&app, row.id),
        (TaskCommand::CompareSnapshot, true)
    );
    let command = MenuCommand::AgentTask(TaskCommand::CompareSnapshot);
    app.run_agent_task_menu(command, row.id);
    let compared = |app: &App| {
        let compare = app.log_view()?.compare.clone()?;
        let files = compare.files?;
        let names = files
            .iter()
            .map(|f| winc_editor::display_name(&f.path).into_owned());
        Some((compare.from, names.collect::<Vec<_>>()))
    };
    wait(&mut app, "比较", |app| compared(app).is_some());
    let (from, files) = compared(&app).unwrap();
    assert_eq!(from, c.base);
    assert_eq!(files, ["a", "new"]);
    assert_eq!(git(&c.dir, &["status", "--porcelain"]), " M a\n?? new\n");

    // 老记录没有基准。
    let (app, row) = c.open(&c.dir, "");
    assert_eq!(
        compare_item(&app, row.id),
        (TaskCommand::CompareSnapshot, false)
    );
}

#[test]
fn a_comparison_is_done_by_the_window_of_the_worktree() {
    let c = Case::new();
    std::fs::write(c.dir.join("a"), "任务改的\n").unwrap();
    let mut winc = Winc::new(None, None);
    let (app, row) = c.open(&c.repo, &c.base);
    let main = winc.add_detached(app);
    let mut tree = opened(&c.dir);
    tree.git.root = Some(c.dir.clone());
    tree.git.status = Some(Default::default());
    let tree = winc.add_detached(tree);
    winc.settle_for_test();
    let command = MenuCommand::AgentTask(TaskCommand::CompareSnapshot);
    winc.app(main).run_agent_task_menu(command, row.id);
    winc.settle_for_test();
    assert!(winc.app(main).log_view().is_none());
    wait(winc.app(tree), "比较", |app| {
        let compare = app.log_view().and_then(|v| v.compare.as_ref());
        compare.is_some_and(|x| x.from == c.base && x.files.as_ref().is_some_and(|f| f.len() == 1))
    });
}
