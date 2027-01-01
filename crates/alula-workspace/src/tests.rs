use super::*;
use std::fs;

fn repo() -> (tempfile::TempDir, PathBuf, Git) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("project with spaces");
    fs::create_dir(&dir).unwrap();
    let git = Git::find(&winc_editor::shell::Shell::default()).unwrap();
    git.trust_all(true);
    git.operate(&dir, &["init", "-b", "main"]).unwrap();
    fs::write(dir.join("file"), "original").unwrap();
    git.operate(&dir, &["add", "file"]).unwrap();
    git.operate(
        &dir,
        &[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.org",
            "commit",
            "-m",
            "initial",
            "--no-gpg-sign",
        ],
    )
    .unwrap();
    (temp, dir, git)
}

#[test]
fn discovers_external_trees_and_refuses_moved_or_switched_tasks() {
    let (temp, root, git) = repo();
    let path = temp.path().join("linked");
    git.operate(
        &root,
        &[
            "worktree",
            "add",
            "--no-track",
            "-b",
            "task",
            "--end-of-options",
            path.to_str().unwrap(),
            "main",
        ],
    )
    .unwrap();
    assert!(matches_task(&root, &path, "task"));
    assert!(!matches_task(&root, &root, "main"));
    assert!(!matches_task(&root, &path.join("gone"), "task"));
    fs::write(path.join("new"), "data").unwrap();
    let trees = discover(&git, &root).unwrap();
    assert_eq!(trees.len(), 2);
    assert_eq!(trees[0].changes, Some(0));
    assert_eq!(trees[1].changes, Some(1));
    git.operate(&path, &["switch", "-c", "other"]).unwrap();
    assert!(!matches_task(&root, &path, "task"));
    git.operate(
        &root,
        &[
            "worktree",
            "move",
            path.to_str().unwrap(),
            temp.path().join("moved").to_str().unwrap(),
        ],
    )
    .unwrap();
    assert!(!matches_task(&root, &path, "other"));
}

#[test]
fn staged_only_change_with_identical_working_bytes_counts_as_overlap() {
    let (_temp, root, git) = repo();
    let file = root.join("file");
    let stage = |text: &str| {
        fs::write(&file, text).unwrap();
        git.operate(&root, &["add", "file"]).unwrap();
        fs::write(&file, "unstaged").unwrap();
    };
    stage("A");
    let before = Snapshot::capture(&git, &root).unwrap();
    stage("B");
    fs::write(root.join("new"), "new").unwrap();
    let now = Snapshot::capture(&git, &root).unwrap();
    let delta = before.compare(&now);
    assert_eq!(
        (
            delta.before,
            delta.added,
            delta.modified,
            delta.overlap,
            delta.remaining
        ),
        (1, 1, 0, 1, 2)
    );
    assert_eq!(now.compare(&now).overlap, 0);
}

#[test]
fn local_remote_head_is_preferred_without_network_access() {
    let (_temp, root, git) = repo();
    assert!(git.task_base(&root).is_none());
    git.operate(
        &root,
        &["update-ref", "refs/remotes/origin/develop", "HEAD"],
    )
    .unwrap();
    git.operate(
        &root,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/develop",
        ],
    )
    .unwrap();
    assert_eq!(
        git.task_base(&root).as_deref(),
        Some("refs/remotes/origin/develop")
    );
}

#[test]
fn counts_deleted_files_and_flags_a_commit_without_claiming_authorship() {
    let (_temp, root, git) = repo();
    let first = Snapshot::capture(&git, &root).unwrap();
    let first: Snapshot = serde_json::from_slice(&serde_json::to_vec(&first).unwrap()).unwrap();
    fs::remove_file(root.join("file")).unwrap();
    let deleted = Snapshot::capture(&git, &root).unwrap();
    assert_eq!(first.compare(&deleted).modified, 1);
    git.operate(
        &root,
        &[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.org",
            "commit",
            "-am",
            "delete",
            "--no-gpg-sign",
        ],
    )
    .unwrap();
    let committed = Snapshot::capture(&git, &root).unwrap();
    assert!(first.compare(&committed).head_changed);
    assert_eq!(deleted.compare(&committed).remaining, 0);
    assert_eq!(deleted.compare(&committed).overlap, 1);
    assert!(first.still_here(&root));
    git.operate(&root, &["switch", "-c", "changed"]).unwrap();
    assert!(!first.still_here(&root));
}
