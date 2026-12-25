//! 没有窗口时建工作树：同意过的准备命令在里面运行，没同意过的什么都不做。

use alula_agent::chat::Backend;

use super::super::new::Prepared;
use super::super::new_by_phone::{NoTree, PhoneTree};
use super::*;
use crate::chat::remote::Message;
use crate::testing::{Approvals, git, repo};

fn settings(dir: &Path) -> AgentSettings {
    let program = crate::hub::test_support::fake_claude(dir);
    let mut settings = AgentSettings::with_program(Backend::Claude, program);
    settings.worktree_root = Some(dir.join("trees").display().to_string());
    settings
}

#[test]
fn an_approved_setup_command_runs_in_the_new_worktree_before_the_agent_starts() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = repo(tmp.path());
    let settings = settings(tmp.path());
    let mut approvals = Approvals::new(tmp.path());

    let refused = PhoneTree::find(&repo, &settings, &approvals);
    assert_eq!(refused.err(), Some(NoTree::SetupUnapproved));
    assert_eq!(git(&repo, &["branch", "--list", "agent/*"]), "", "没有建");

    let (setup, _) = approvals.unapproved(&repo).unwrap();
    approvals.approve(&repo, setup.config());
    let tree = PhoneTree::find(&repo, &settings, &approvals).unwrap();
    let mut session = Session::default();
    session.dir.clone_from(&repo);
    let first = Message {
        sent: Some("sent".into()),
        ..Message::plain("Fix login")
    };
    tree.start(&mut session, first, &settings, None);
    assert_eq!(
        session.poll_prep(),
        Prepared::Ready,
        "{:?}",
        session.entries
    );
    assert!(session.chat.is_some(), "{:?}", session.entries);
    assert_ne!(session.dir, repo);
    assert!(session.dir.join("ran").exists(), "在新工作树里运行");
    assert!(!repo.join("ran").exists());
    assert_eq!(
        git(&session.dir, &["branch", "--show-current"]),
        "agent/fix-login"
    );
    session.release();
}

#[test]
fn a_delegated_tree_waits_for_consent_to_the_command_it_would_run() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = repo(tmp.path());
    let settings = settings(tmp.path());
    let mut approvals = Approvals::new(tmp.path());
    let mut session = Session::default();
    session.dir.clone_from(&repo);

    // 写进派活的审批里，要用户看过。
    let plan = session.tree_plan(&settings, &approvals).unwrap();
    let line = plan.setup.as_ref().unwrap().line();
    assert_eq!(plan.detail.as_deref(), Some(line.as_str()));
    // 只是算好了放在哪里，什么都没建、没记、没运行。
    assert!(approvals.approved.is_empty() && !repo.join("ran").exists());
    assert_eq!(git(&repo, &["worktree", "list"]).lines().count(), 1);

    let (setup, _) = approvals.unapproved(&repo).unwrap();
    approvals.approve(&repo, setup.config());
    let plan = session.tree_plan(&settings, &approvals).unwrap();
    assert!(plan.setup.is_some() && plan.detail.is_none());
}
