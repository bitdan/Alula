//! 在临时仓库里检查快照、并入和清理。
use super::super::tests::{
    fixtures::{append_config, fixture_command, init_repo, remove_repo},
    real_git,
};
use super::*;
use std::fs as disk;

struct Case {
    git: Git,
    root: PathBuf,
    dir: PathBuf,
    cancel: Cancel,
}
impl Drop for Case {
    fn drop(&mut self) {
        remove_repo(self.root.parent().unwrap()).unwrap();
    }
}
fn sh(root: &Path, args: &[&str]) -> String {
    let out = fixture_command(root)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?} {out:?}");
    String::from_utf8(out.stdout).unwrap()
}
fn show_bytes(root: &Path, rev: &str) -> Vec<u8> {
    let out = fixture_command(root).args(["show", rev]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    out.stdout
}
fn state(root: &Path) -> (Vec<u8>, Vec<String>) {
    (
        disk::read(git_dir(root).unwrap().join("index")).unwrap(),
        [
            &["rev-parse", "HEAD"][..],
            &["symbolic-ref", "HEAD"],
            &["for-each-ref", "refs/heads"],
            &["stash", "list"],
            &["reflog", "show", "HEAD"],
        ]
        .map(|args| sh(root, args))
        .to_vec(),
    )
}
impl Case {
    fn new(name: &str) -> Option<Self> {
        let git = real_git()?;
        let tmp = crate::test_util::scratch(name);
        let root = tmp.join("repo");
        disk::create_dir_all(&root).unwrap();
        init_repo(&root);
        let case = Self {
            git,
            root,
            dir: tmp.join("工作 树"),
            cancel: Cancel::default(),
        };
        let r = &case.root;
        if !case.git.supports_snapshots(r, &case.cancel) {
            return None;
        }
        append_config(r, "[core]\n autocrlf = true\n");
        disk::write(r.join("a"), "one\n2\n3\n4\n5\n6\nlast\n").unwrap();
        disk::write(r.join("b"), "old\n").unwrap();
        disk::write(r.join(".gitignore"), "*.tmp\n").unwrap();
        sh(r, &["add", "."]);
        sh(r, &["commit", "-qm", "init"]);
        Some(case)
    }
    fn start(&self) -> String {
        let base = self.git.snapshot(&self.root, &self.cancel).unwrap();
        self.git
            .add_snapshot_worktree(&self.root, &self.dir, "agent/test", &base, &self.cancel)
            .unwrap();
        base
    }
    fn plan(&self, base: &str) -> PreparedIntegration {
        self.git
            .prepare_integration(&self.root, &self.dir, base, &[], &self.cancel)
            .unwrap()
    }
    fn apply(&self, base: &str) -> Integration {
        self.git
            .apply_integration(self.plan(base), &self.cancel)
            .unwrap()
    }
}

#[test]
fn snapshot_preserves_index_time_for_same_second_edits() {
    let Some(c) = Case::new("racy-index") else {
        return;
    };
    append_config(&c.root, "[core]\n trustctime = false\n");
    let index = git_dir(&c.root).unwrap().join("index");
    let when = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    let set_time = |path: &Path, time| {
        let file = disk::OpenOptions::new().write(true).open(path).unwrap();
        file.set_times(disk::FileTimes::new().set_modified(time))
            .unwrap();
    };
    set_time(&c.root.join("a"), when);
    sh(&c.root, &["add", "-A"]);
    set_time(&index, when);
    disk::write(c.root.join("a"), "two\n2\n3\n4\n5\n6\nlast\n").unwrap();
    set_time(&c.root.join("a"), when);
    set_time(&index, when);

    let raced = index.with_file_name("index-raced");
    disk::copy(&index, &raced).unwrap();
    set_time(&raced, when + std::time::Duration::from_secs(1));
    let out = fixture_command(&c.root)
        .env("GIT_INDEX_FILE", &raced)
        .args(["add", "-A"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let raced_tree = fixture_command(&c.root)
        .env("GIT_INDEX_FILE", &raced)
        .args(["write-tree"])
        .output()
        .unwrap();
    let raced_tree = String::from_utf8(raced_tree.stdout).unwrap();
    assert_eq!(
        sh(&c.root, &["show", &format!("{}:a", raced_tree.trim())]),
        "one\n2\n3\n4\n5\n6\nlast\n"
    );
    let before = disk::read(&index).unwrap();
    let index_time = disk::metadata(&index).unwrap().modified().unwrap();
    let snapshot = c.git.snapshot(&c.root, &c.cancel).unwrap();
    assert_eq!(
        sh(&c.root, &["show", &format!("{snapshot}:a")]),
        "two\n2\n3\n4\n5\n6\nlast\n"
    );
    assert_eq!(disk::read(&index).unwrap(), before);
    assert_eq!(
        disk::metadata(&index).unwrap().modified().unwrap(),
        index_time
    );
}

#[test]
fn dirty_snapshot_and_clean_integration() {
    let Some(c) = Case::new("clean") else { return };
    let (r, w) = (&c.root, &c.dir);
    disk::write(r.join("b"), "stage").unwrap();
    sh(r, &["add", "b"]);
    disk::write(r.join("b"), "working").unwrap();
    disk::write(r.join("ignored.tmp"), "ignore").unwrap();
    disk::write(r.join("新 文件"), [0, 255, 3]).unwrap();
    let before = state(r);
    let id = c.git.snapshot(r, &c.cancel).unwrap();
    assert_eq!(before, state(r));
    assert_eq!(sh(r, &["show", "-s", "--format=%an", &id]).trim(), "Winc");
    let base = c.start();
    assert_eq!(disk::read(w.join("b")).unwrap(), b"working");
    assert!(!w.join("ignored.tmp").exists());
    disk::rename(w.join("新 文件"), w.join("改 名")).unwrap();
    disk::remove_file(w.join("b")).unwrap();
    disk::write(w.join("a"), "new\n2\n3\n4\n5\n6\nlast\n").unwrap();
    disk::write(r.join("a"), "one\n2\n3\n4\n5\n6\nuser\n").unwrap();
    disk::write(w.join("cache.tmp"), "build").unwrap();
    let before = state(r);
    let worker = state(w);
    let plan = c.plan(&base);
    let list: Vec<_> = plan.files().map(Path::to_owned).collect();
    assert_eq!(list.len(), 4);
    assert!(!r.join("改 名").exists());
    let Integration::Integrated { files, mut cleanup } =
        c.git.apply_integration(plan, &c.cancel).unwrap()
    else {
        panic!()
    };
    assert_eq!(files, list);
    assert_eq!(state(r), before);
    assert_eq!(state(w), worker);
    assert_eq!(disk::read(r.join("改 名")).unwrap(), [0, 255, 3]);
    assert!(!r.join("b").exists());
    assert_eq!(
        disk::read(r.join("a")).unwrap(),
        b"new\r\n2\r\n3\r\n4\r\n5\r\n6\r\nuser\r\n"
    );
    assert!(matches!(c.apply(&base),Integration::Integrated{files,..} if files.is_empty()));
    disk::write(w.join("later"), "keep").unwrap();
    assert!(c.git.cleanup_snapshot(&mut cleanup, &c.cancel).is_err());
    disk::remove_file(w.join("later")).unwrap();
    // 工作树已经删除，分支被锁定。解除锁定后从剩余步骤继续。
    let lock = r.join(".git/refs/heads/agent/test.lock");
    disk::create_dir_all(lock.parent().unwrap()).unwrap();
    disk::write(&lock, "").unwrap();
    assert!(c.git.cleanup_snapshot(&mut cleanup, &c.cancel).is_err());
    assert!(!w.exists());
    disk::remove_file(lock).unwrap();
    c.git.cleanup_snapshot(&mut cleanup, &c.cancel).unwrap();
    c.git.cleanup_snapshot(&mut cleanup, &c.cancel).unwrap();
    assert!(!w.exists());
    assert!(sh(r, &["branch", "--list", "agent/test"]).is_empty());
}

#[test]
fn conflict_review_tracks_new_files_without_overwriting_staged_changes() {
    let Some(c) = Case::new("parallel-review") else {
        return;
    };
    let (r, w) = (&c.root, &c.dir);
    let base = c.start();
    let first = r.with_file_name("first");
    c.git
        .add_snapshot_worktree(r, &first, "agent/first", &base, &c.cancel)
        .unwrap();
    disk::write(first.join("new"), "first").unwrap();
    disk::write(first.join("a"), "first").unwrap();
    let plan = c
        .git
        .prepare_integration(r, &first, &base, &[], &c.cancel)
        .unwrap();
    assert!(matches!(
        c.git.apply_integration(plan, &c.cancel).unwrap(),
        Integration::Integrated { .. }
    ));
    let before = state(r);
    let head = state(w).1;
    disk::write(w.join("a"), "staged").unwrap();
    sh(w, &["add", "a"]);
    disk::write(w.join("a"), "second").unwrap();
    disk::remove_file(w.join("b")).unwrap();
    let Integration::Conflicts { files, base, .. } = c.apply(&base) else {
        panic!()
    };
    assert_eq!(state(r), before);
    assert_eq!(state(w).1, head);
    assert_eq!(sh(w, &["show", ":a"]), "staged");
    assert_eq!(sh(w, &["diff", "--name-status", &base]), "M\ta\nD\tb\n");
    disk::write(w.join("a"), "resolved").unwrap();
    let plan = c
        .git
        .prepare_integration(r, w, &base, &files, &c.cancel)
        .unwrap();
    assert!(matches!(
        c.git.apply_integration(plan, &c.cancel).unwrap(),
        Integration::Integrated { .. }
    ));
    assert_eq!(disk::read(r.join("a")).unwrap(), b"resolved");
    assert_eq!(disk::read(r.join("new")).unwrap(), b"first");
    assert!(!r.join("b").exists());
}

#[test]
fn conflict_and_retry() {
    let Some(c) = Case::new("conflict") else {
        return;
    };
    let (r, w) = (&c.root, &c.dir);
    let base = c.start();
    disk::write(r.join("a"), "here\n").unwrap();
    disk::write(w.join("a"), "there\n").unwrap();
    disk::remove_file(r.join("b")).unwrap();
    disk::write(w.join("b"), "modified\n").unwrap();
    let before = state(r);
    let plan = c.plan(&base);
    assert_eq!(plan.files().count(), 0);
    let Integration::Conflicts { files, base, .. } =
        c.git.apply_integration(plan, &c.cancel).unwrap()
    else {
        panic!()
    };
    assert_eq!(files, [w.join("a"), w.join("b")]);
    assert_eq!(state(r), before);
    assert_eq!(disk::read(r.join("a")).unwrap(), b"here\n");
    assert!(!r.join("b").exists());
    assert_eq!(
        sh(r, &["show", "refs/winc/snapshots/agent/test:a"]),
        "there\n"
    );
    sh(r, &["gc", "--prune=now"]);
    assert_eq!(sh(r, &["show", &format!("{base}:a")]), "here\n");
    let retry = || c.git.prepare_integration(r, w, &base, &files, &c.cancel);
    assert!(
        disk::read_to_string(w.join("a"))
            .unwrap()
            .contains("<<<<<<< ")
    );
    assert!(retry().is_err());
    disk::write(w.join("a"), ">>>>>>> rest").unwrap();
    assert!(retry().is_err());
    disk::write(w.join("a"), "reworked\n").unwrap();
    disk::write(r.join("a"), "second\n").unwrap();
    disk::write(r.join("another"), "new").unwrap();
    let second = retry().unwrap();
    let lock = git_dir(w).unwrap().join("index.lock");
    disk::write(&lock, "").unwrap();
    let worker = second.worker.commit.clone();
    let Integration::Conflicts {
        files,
        base,
        worker: returned_worker,
        ..
    } = c.git.apply_integration(second, &c.cancel).unwrap()
    else {
        panic!()
    };
    disk::remove_file(lock).unwrap();
    assert_eq!(returned_worker, worker);
    sh(r, &["gc", "--prune=now"]);
    assert_eq!(
        sh(r, &["show", "refs/winc/snapshots/agent/test:a"]),
        "there\n"
    );
    assert_eq!(sh(r, &["show", &format!("{worker}:a")]), "reworked\n");
    assert_eq!(sh(r, &["show", &format!("{base}:a")]), "second\n");
    let retry = || c.git.prepare_integration(r, w, &base, &files, &c.cancel);
    disk::write(w.join("a"), "=======\n <<<<<<< ok\n").unwrap();
    let Integration::Integrated { mut cleanup, .. } = c
        .git
        .apply_integration(retry().unwrap(), &c.cancel)
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(disk::read(r.join("b")).unwrap(), b"modified\r\n");
    c.git.cleanup_snapshot(&mut cleanup, &c.cancel).unwrap();
    assert!(sh(r, &["for-each-ref", "refs/winc"]).is_empty());
}

#[test]
fn markerless_conflicts_report_binary_and_modify_delete_both_directions() {
    for (name, lead_delete, worker_delete) in [
        ("modify-delete-lead", false, true),
        ("modify-delete-worker", true, false),
    ] {
        let Some(c) = Case::new(name) else { return };
        let (r, w) = (&c.root, &c.dir);
        disk::write(r.join("bin"), [0, 1, 2, 3]).unwrap();
        sh(r, &["add", "bin"]);
        sh(r, &["commit", "-qm", "binary"]);
        let base = c.start();
        disk::write(r.join("bin"), [0, 4, 5, 6]).unwrap();
        disk::write(w.join("bin"), [0, 7, 8, 9]).unwrap();
        if lead_delete {
            disk::remove_file(r.join("a")).unwrap();
        } else {
            disk::write(r.join("a"), "lead\n").unwrap();
        }
        if worker_delete {
            disk::remove_file(w.join("a")).unwrap();
        } else {
            disk::write(w.join("a"), "worker\n").unwrap();
        }
        let before = state(r);
        let Integration::Conflicts {
            files,
            markerless,
            worker,
            ..
        } = c.apply(&base)
        else {
            panic!()
        };
        assert_eq!(markerless, [w.join("a"), w.join("bin")]);
        assert_eq!(files, markerless);
        assert_eq!(state(r), before);
        assert_eq!(show_bytes(r, &format!("{worker}:bin")), [0, 7, 8, 9]);
        if !worker_delete {
            assert_eq!(sh(r, &["show", &format!("{worker}:a")]), "worker\n");
        }
    }
}

#[test]
fn mixed_text_and_markerless_conflicts_keep_lead_unchanged() {
    let Some(c) = Case::new("mixed-markerless") else {
        return;
    };
    let (r, w) = (&c.root, &c.dir);
    disk::write(r.join("bin"), [0, 1, 2, 3]).unwrap();
    sh(r, &["add", "bin"]);
    sh(r, &["commit", "-qm", "binary"]);
    let base = c.start();
    disk::write(r.join("a"), "lead\n").unwrap();
    disk::write(w.join("a"), "worker\n").unwrap();
    disk::write(r.join("bin"), [0, 4, 5, 6]).unwrap();
    disk::write(w.join("bin"), [0, 7, 8, 9]).unwrap();
    let before = state(r);
    let Integration::Conflicts {
        files,
        markerless,
        worker,
        ..
    } = c.apply(&base)
    else {
        panic!()
    };
    assert_eq!(files, [w.join("a"), w.join("bin")]);
    assert_eq!(markerless, [w.join("bin")]);
    assert_eq!(state(r), before);
    assert_eq!(show_bytes(r, &format!("{worker}:bin")), [0, 7, 8, 9]);
}

#[test]
fn previous_conflict_path_that_is_directory_is_rejected() {
    let Some(c) = Case::new("unreadable-previous-conflict") else {
        return;
    };
    let (r, w) = (&c.root, &c.dir);
    let base = c.start();
    disk::write(r.join("a"), "lead\n").unwrap();
    disk::write(w.join("a"), "worker\n").unwrap();
    let Integration::Conflicts { files, .. } = c.apply(&base) else {
        panic!()
    };
    disk::remove_file(w.join("a")).unwrap();
    disk::create_dir(w.join("a")).unwrap();
    assert!(
        c.git
            .prepare_integration(r, w, &base, &files, &c.cancel)
            .is_err()
    );
}

#[test]
fn late_edits_and_ignored_files_survive() {
    let Some(c) = Case::new("late") else { return };
    let (r, w) = (&c.root, &c.dir);
    let base = c.start();
    disk::write(w.join("a"), "worker").unwrap();
    let plan = c.plan(&base);
    disk::write(r.join("a"), "late").unwrap();
    assert!(c.git.apply_integration(plan, &c.cancel).is_err());
    assert_eq!(disk::read(r.join("a")).unwrap(), b"late");
    disk::write(w.join("protected.tmp"), "incoming").unwrap();
    sh(w, &["add", "-f", "protected.tmp"]);
    disk::write(r.join("protected.tmp"), "secret").unwrap();
    disk::write(w.join("a"), disk::read(r.join("a")).unwrap()).unwrap();
    let err = c
        .git
        .apply_integration(c.plan(&base), &c.cancel)
        .unwrap_err();
    assert!(err.contains("protected.tmp"), "{err}");
    assert_eq!(disk::read(r.join("protected.tmp")).unwrap(), b"secret");
    disk::write(w.join("a"), "conflict").unwrap();
    disk::write(r.join("local.tmp"), "incoming").unwrap();
    sh(r, &["add", "-f", "local.tmp"]);
    disk::write(w.join("local.tmp"), "keep").unwrap();
    assert!(c.git.apply_integration(c.plan(&base), &c.cancel).is_err());
    assert_eq!(disk::read(w.join("local.tmp")).unwrap(), b"keep");
    assert_eq!(disk::read(w.join("a")).unwrap(), b"conflict");
}

#[test]
fn nested_repositories_and_linked_root() {
    let Some(mut c) = Case::new("nested") else {
        return;
    };
    let r = &c.root;
    c.dir = r.join("inner");
    let nested = r.join("nested");
    disk::create_dir(&nested).unwrap();
    init_repo(&nested);
    let head = sh(r, &["rev-parse", "HEAD"]);
    sh(
        r,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            "160000",
            head.trim(),
            "module",
        ],
    );
    let base = c.start();
    let snap = c.git.snapshot(r, &c.cancel).unwrap();
    assert_eq!(
        sh(r, &["rev-parse", &format!("{base}^{{tree}}")]),
        sh(r, &["rev-parse", &format!("{snap}^{{tree}}")])
    );
    let tree = sh(r, &["ls-tree", &snap]);
    assert!(!tree.contains("inner") && !tree.contains("nested"));
    assert!(tree.contains(&format!("160000 commit {}\tmodule", head.trim())));
    disk::write(c.dir.join("b"), "linked").unwrap();
    let linked = c.git.snapshot(&c.dir, &c.cancel).unwrap();
    assert_eq!(sh(r, &["show", &format!("{linked}:b")]), "linked");
}

#[test]
fn refuses_busy_untrusted_and_unsupported_repositories() {
    let Some(c) = Case::new("busy") else { return };
    let base = c.start();
    let r = &c.root;
    let empty = r.parent().unwrap().join("empty");
    disk::create_dir(&empty).unwrap();
    init_repo(&empty);
    assert!(c.git.snapshot(&empty, &c.cancel).is_err());
    let target = winc_backend::Target::new("dev").unwrap();
    assert!(
        c.git
            .snapshot(&winc_backend::virtual_path(&target, b"/repo"), &c.cancel)
            .is_err()
    );
    #[cfg(windows)]
    assert!(
        c.git
            .snapshot(Path::new(r"\\wsl.localhost\Ubuntu\home\me"), &c.cancel)
            .is_err()
    );
    for root in [r, &c.dir] {
        let dir = git_dir(root).unwrap();
        for name in [
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "rebase-merge",
            "rebase-apply",
        ] {
            let path = dir.join(name);
            if name.starts_with("rebase") {
                disk::create_dir(&path).unwrap()
            } else {
                disk::write(&path, "").unwrap()
            }
            assert!(c.git.snapshot(root, &c.cancel).is_err());
            fs::remove_all(path).unwrap();
        }
        let blob = sh(root, &["rev-parse", "HEAD:a"]);
        let mut child = fixture_command(root)
            .args(["update-index", "--index-info"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        writeln!(child.stdin.take().unwrap(), "100644 {} 2\tu", blob.trim()).unwrap();
        assert!(child.wait().unwrap().success());
        assert!(c.git.snapshot(root, &c.cancel).is_err());
        assert!(disk::read_dir(dir).unwrap().all(|e| {
            !e.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("winc-snapshot-")
        }));
    }
    append_config(r, "[core]\n fsmonitor = unsafe\n");
    c.git.inspect(r).unwrap();
    assert_eq!(
        c.git.snapshot(r, &c.cancel).unwrap_err(),
        c.git.require_trust(r).unwrap_err()
    );
    assert!(
        c.git
            .add_snapshot_worktree(r, &empty, "other", &base, &c.cancel)
            .is_err()
    );
    c.cancel.cancel();
    assert!(!c.git.supports_snapshots(&c.dir, &c.cancel));
}

#[cfg(windows)]
#[test]
fn locked_files_roll_back_and_cleanup_can_resume() {
    use std::os::windows::fs::OpenOptionsExt;
    let Some(c) = Case::new("locked") else { return };
    let (r, w) = (&c.root, &c.dir);
    let base = c.start();
    disk::create_dir(w.join("0")).unwrap();
    disk::write(w.join("0/new"), "new").unwrap();
    disk::write(w.join("a"), "first").unwrap();
    disk::write(w.join("b"), "second").unwrap();
    let lock = |path: PathBuf| {
        disk::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(path)
            .unwrap()
    };
    let before = disk::read(r.join("a")).unwrap();
    let guard = lock(r.join("b"));
    assert!(c.git.apply_integration(c.plan(&base), &c.cancel).is_err());
    assert!(!r.join("0").exists());
    assert_eq!(disk::read(r.join("a")).unwrap(), before);
    drop(guard);
    let Integration::Integrated { mut cleanup, .. } = c.apply(&base) else {
        panic!()
    };
    disk::write(w.join("busy.tmp"), "ignored").unwrap();
    let guard = lock(w.join("busy.tmp"));
    assert!(c.git.cleanup_snapshot(&mut cleanup, &c.cancel).is_err());
    drop(guard);
    cleanup = SnapshotCleanup::parse(&Json::parse(&cleanup.json().compact()).unwrap()).unwrap();
    c.git.cleanup_snapshot(&mut cleanup, &c.cancel).unwrap();
    assert!(!w.exists());
}

#[test]
fn snapshot_needs_no_identity_signature_or_hooks() {
    let Some(mut c) = Case::new("identity") else {
        return;
    };
    let r = &c.root;
    let vars = std::env::vars_os()
        .filter(|(key, _)| !key.to_string_lossy().starts_with("GIT_"))
        .collect();
    c.git.shell = Shell::with_vars(vars);
    append_config(
        r,
        "[user]\n name =\n email =\n useConfigOnly = true\n[commit]\n gpgSign = true\n[gpg]\n program = winc-no-such-signer\n[core]\n hooksPath = .git/hooks\n",
    );
    let hook = r.join(".git/hooks/post-index-change");
    disk::create_dir_all(hook.parent().unwrap()).unwrap();
    disk::write(&hook, "#!/bin/sh\necho hook > ran-hook\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        disk::set_permissions(&hook, disk::Permissions::from_mode(0o755)).unwrap();
    }
    let risks = c.git.inspect(r).unwrap();
    c.git.trust(r, risks.fingerprint);
    disk::write(r.join("a"), "change").unwrap();
    let id = c.git.snapshot(r, &c.cancel).unwrap();
    assert!(!r.join("ran-hook").exists());
    let info = sh(r, &["show", "-s", "--format=%an %ae %cn %ce", &id]);
    assert_eq!(
        info.trim(),
        "Winc snapshot@winc.invalid Winc snapshot@winc.invalid"
    );
    c.cancel.cancel();
    assert!(c.git.snapshot(r, &c.cancel).is_err());
}

#[test]
fn only_removes_directories_emptied_by_integration() {
    let Some(c) = Case::new("empty-dirs") else {
        return;
    };
    let (r, w) = (&c.root, &c.dir);
    for dir in ["outer/inner", "keep", "empty"] {
        disk::create_dir_all(r.join(dir)).unwrap();
    }
    for path in ["outer/inner/file", "keep/file"] {
        disk::write(r.join(path), "old").unwrap();
    }
    disk::write(r.join("keep/ignored.tmp"), "keep").unwrap();
    let base = c.start();
    for path in ["outer/inner/file", "keep/file"] {
        disk::remove_file(w.join(path)).unwrap();
    }
    assert!(matches!(c.apply(&base), Integration::Integrated { .. }));
    assert!(!r.join("outer").exists());
    assert!(r.join("empty").is_dir());
    assert!(r.join("keep/ignored.tmp").is_file());
}

#[test]
fn publish_refuses_a_file_that_just_appeared() {
    let Some(c) = Case::new("appeared") else {
        return;
    };
    let path = c.root.join("new");
    let new = Replacement::prepare(&c.root.join("a"), &path).unwrap();
    disk::write(&path, "late").unwrap();
    assert!(publish(&new.0, &path).is_err());
    assert_eq!(disk::read(path).unwrap(), b"late");
}

#[cfg(windows)]
#[test]
fn installed_and_restored_files_inherit_no_git_acl() {
    use std::os::windows::fs::OpenOptionsExt;
    // 只拒绝匿名登录，测试进程仍能读写仓库。按 SID 查询，不依赖系统语言。
    const SID: &str = "S-1-5-7";
    fn acl(path: &Path, args: &[&str]) -> String {
        let out = Command::new("icacls")
            .arg(path)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }
    struct Restore(PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            acl(&self.0, &["/remove:d", &format!("*{SID}")]);
        }
    }
    for conflict in [false, true] {
        let Some(c) = Case::new("inherit") else {
            return;
        };
        let (r, w) = (&c.root, &c.dir);
        let base = c.start();
        let git = r.join(".git");
        acl(&git, &["/deny", &format!("*{SID}:(OI)(CI)(W,D,Rc,DC)")]);
        let _restore = Restore(git);
        let find = |path: &Path| acl(path, &["/findsid", &format!("*{SID}")]);
        let absent = find(&r.join("a"));
        let (dest, other) = if conflict { (w, r) } else { (r, w) };
        let probe = git_dir(dest).unwrap().join("acl-probe");
        disk::write(&probe, "").unwrap();
        assert_ne!(find(&probe), absent);
        disk::remove_file(probe).unwrap();
        for p in ["a", "b"] {
            disk::write(other.join(p), "incoming\n").unwrap();
            if conflict {
                disk::write(dest.join(p), "worker\n").unwrap();
            }
        }
        disk::write(other.join("0"), "new\n").unwrap();
        let before = disk::read(dest.join("a")).unwrap();
        let guard = disk::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(dest.join("b"))
            .unwrap();
        assert!(c.git.apply_integration(c.plan(&base), &c.cancel).is_err());
        drop(guard);
        let check = || {
            for entry in disk::read_dir(dest).unwrap() {
                let file = entry.unwrap();
                assert!(
                    !file
                        .file_name()
                        .to_string_lossy()
                        .starts_with("winc-snapshot-")
                );
                if file.file_name() != ".git" {
                    assert_eq!(find(&file.path()), absent, "{:?}", file.path());
                }
            }
        };
        assert_eq!(disk::read(dest.join("a")).unwrap(), before);
        assert!(!dest.join("0").exists());
        check();
        assert_eq!(
            matches!(c.apply(&base), Integration::Conflicts { .. }),
            conflict
        );
        assert_ne!(disk::read(dest.join("a")).unwrap(), before);
        assert!(dest.join("0").is_file());
        check();
    }
}

#[cfg(unix)]
#[test]
fn installs_executable_and_relative_symlink() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let Some(c) = Case::new("mode") else { return };
    let base = c.start();
    disk::write(c.dir.join("script"), "#!/bin/sh\n").unwrap();
    disk::set_permissions(c.dir.join("script"), disk::Permissions::from_mode(0o755)).unwrap();
    symlink("script", c.dir.join("link")).unwrap();
    assert!(matches!(c.apply(&base), Integration::Integrated { .. }));
    assert_ne!(
        disk::metadata(c.root.join("script"))
            .unwrap()
            .permissions()
            .mode()
            & 0o111,
        0
    );
    assert_eq!(
        disk::read_link(c.root.join("link")).unwrap(),
        Path::new("script")
    );
}

#[test]
fn cleanup_resumes_from_original_record() {
    for stage in 0..5 {
        let Some(c) = Case::new(&format!("resume-{stage}")) else {
            return;
        };
        let Integration::Integrated { cleanup, .. } = c.apply(&c.start()) else {
            panic!()
        };
        let before = cleanup.json();
        let path = &cleanup.removing;
        disk::rename(&c.dir, path).unwrap();
        if stage == 4 {
            disk::rename(path, c.root.parent().unwrap().join("other")).unwrap();
            disk::create_dir(path).unwrap();
            disk::write(path.join("keep"), "safe").unwrap();
            assert!(
                c.git
                    .cleanup_snapshot(&mut SnapshotCleanup::parse(&before).unwrap(), &c.cancel)
                    .is_err()
            );
            assert!(path.join("keep").exists());
            continue;
        }
        if stage >= 1 {
            sh(
                &c.root,
                &[
                    "worktree",
                    "remove",
                    "--force",
                    "--",
                    c.dir.to_str().unwrap(),
                ],
            );
        }
        if stage >= 2 {
            disk::remove_file(path.join("a")).unwrap();
        }
        if stage >= 3 {
            disk::remove_dir_all(path).unwrap();
        }
        c.git
            .cleanup_snapshot(&mut SnapshotCleanup::parse(&before).unwrap(), &c.cancel)
            .unwrap();
        assert!(!path.exists());
        assert!(sh(&c.root, &["for-each-ref", "refs/heads/agent", "refs/winc"]).is_empty());
    }
}

#[test]
fn a_removed_task_deletes_only_the_branch_it_recorded() {
    let Some(c) = Case::new("discard") else {
        return;
    };
    disk::write(c.root.join("a"), "未提交\n").unwrap();
    c.start();
    let find = |name: &str| c.git.snapshot_branch(&c.root, &c.dir, name, &c.cancel);
    let refs = || sh(&c.root, &["for-each-ref", "--format=%(refname)"]);
    let drop = |b: &SnapshotBranch| c.git.delete_snapshot_branch(&c.root, b, &c.cancel);
    assert_eq!(
        find("agent/other").unwrap_err(),
        t!("git-snapshot-branch-changed")
    );
    let old = find("agent/test").unwrap();
    assert_eq!(old.name(), "agent/test");
    for name in ["snapshots/agent/test", "rounds/agent/test/1"] {
        let name = format!("refs/winc/{name}");
        sh(&c.root, &["update-ref", &name, "agent/test"]);
    }
    sh(&c.root, &["branch", "agent/test2", "agent/test"]);
    // 工作树还在，不删。
    assert_eq!(drop(&old).unwrap_err(), t!("git-snapshot-branch-held"));
    // 确认以后又有了新提交，不删。
    sh(&c.dir, &["commit", "-qm", "later", "--allow-empty"]);
    let new = find("agent/test").unwrap();
    let dir = c.dir.display().to_string();
    sh(&c.root, &["worktree", "remove", "--force", &dir]);
    assert_eq!(drop(&old).unwrap_err(), t!("git-snapshot-branch-changed"));
    assert!(refs().contains("refs/heads/agent/test\n") && refs().contains("refs/winc/"));
    // 被另一个工作树签出，不删。
    sh(&c.root, &["worktree", "add", "-q", &dir, "agent/test"]);
    assert_eq!(drop(&new).unwrap_err(), t!("git-snapshot-branch-held"));
    sh(&c.root, &["worktree", "remove", "--force", &dir]);
    drop(&new).unwrap();
    assert!(!refs().contains("refs/heads/agent/test\n") && !refs().contains("refs/winc/"));
    assert!(refs().contains("refs/heads/agent/test2"), "别的分支不动");
}
