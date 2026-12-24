//! 在临时目录里记下样子、改文件、再比较。

use std::process::Command;

use super::*;
use crate::tools::shell::Shell;

struct Case {
    git: Option<Git>,
    dir: PathBuf,
}

impl Drop for Case {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Case {
    fn plain(name: &str) -> Self {
        let dir = crate::test_util::scratch(name).join("folder");
        std::fs::create_dir_all(&dir).unwrap();
        Self { git: None, dir }
    }

    /// 一个有一次提交的仓库；没有装 `git` 时为 `None`。
    fn repo(name: &str) -> Option<Self> {
        let mut case = Self::plain(name);
        case.git = Some(Git::find(&Shell::default()).ok()?);
        case.run(&["init", "-q", "-b", "main"]);
        case.run(&["config", "core.autocrlf", "false"]);
        case.write("keep.txt", "keep\n");
        case.write("edit.txt", "one\ntwo\nthree\n");
        case.write("drop.txt", "gone\nsoon\n");
        case.write("src/old.txt", "moved\nas\nis\n");
        case.write(".gitignore", "*.log\nout/\n");
        case.commit();
        Some(case)
    }

    fn run(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(&self.dir)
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
        String::from_utf8(out.stdout).unwrap()
    }

    fn commit(&self) {
        self.run(&["add", "-A"]);
        self.run(&["commit", "-q", "-m", "c"]);
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        let path = self.dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn remove(&self, name: &str) {
        std::fs::remove_file(self.dir.join(name)).unwrap();
    }

    fn capture(&self) -> FolderState {
        // 文件系统的时间比时钟粗一些：隔开一点，刚写的文件才算在这之前。
        std::thread::sleep(Duration::from_millis(30));
        let state = FolderState::capture(self.git.as_ref(), &self.dir, SystemTime::now()).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        state
    }

    /// 变了的文件：名字、原来的和现在的内容，`-` 是不存在，`?` 是不知道。
    fn changes(&self, state: &FolderState) -> Vec<(String, String, String)> {
        let text = |state: &FileState| match state {
            FileState::Missing => "-".to_owned(),
            FileState::Text(text) => text.clone(),
            FileState::Other => "*".to_owned(),
        };
        (state.changes().unwrap().into_iter())
            .map(|c| {
                let name = c.path.strip_prefix(&self.dir).unwrap();
                (
                    name.to_string_lossy().replace('\\', "/"),
                    c.before.as_ref().map_or("?".to_owned(), text),
                    text(&c.after),
                )
            })
            .collect()
    }
}

fn is(found: &[(String, String, String)], wanted: &[(&str, &str, &str)]) {
    let found: Vec<_> = (found.iter())
        .map(|(a, b, c)| (a.as_str(), b.as_str(), c.as_str()))
        .collect();
    assert_eq!(found, wanted);
}

#[test]
fn a_repository_reports_what_changed_and_nothing_else() {
    let Some(case) = Case::repo("folder-state-kinds") else {
        return;
    };
    let state = case.capture();
    is(&case.changes(&state), &[]);
    case.write("edit.txt", "one\nTWO\nthree\n");
    case.write("new/a.txt", "new\n");
    case.remove("drop.txt");
    case.run(&["mv", "src/old.txt", "src/new.txt"]);
    case.write("debug.log", "ignored\n");
    case.write("out/b.txt", "ignored\n");
    case.write("data.bin", b"a\0b");
    case.write("big.txt", vec![b'x'; FILE_LIMIT as usize + 1]);
    is(
        &case.changes(&state),
        &[
            ("drop.txt", "gone\nsoon\n", "-"),
            ("edit.txt", "one\ntwo\nthree\n", "one\nTWO\nthree\n"),
            ("new/a.txt", "-", "new\n"),
            ("src/new.txt", "-", "moved\nas\nis\n"),
            ("src/old.txt", "moved\nas\nis\n", "-"),
        ],
    );
}

#[test]
fn uncommitted_work_from_before_counts_from_how_it_was() {
    let Some(case) = Case::repo("folder-state-dirty") else {
        return;
    };
    case.write("edit.txt", "mine\n");
    case.write("keep.txt", "staged\n");
    case.run(&["add", "keep.txt"]);
    case.write("draft.txt", "draft\n");
    case.write("draft-2.txt", "draft 2\n");
    case.remove("drop.txt");
    let state = case.capture();
    is(&case.changes(&state), &[]);
    case.write("edit.txt", "mine\nagent\n");
    case.write("draft.txt", "draft\nagent\n");
    case.write("drop.txt", "back\n");
    is(
        &case.changes(&state),
        &[
            ("draft.txt", "draft\n", "draft\nagent\n"),
            ("drop.txt", "-", "back\n"),
            ("edit.txt", "mine\n", "mine\nagent\n"),
        ],
    );
}

#[test]
fn changes_committed_on_the_way_are_still_found() {
    let Some(case) = Case::repo("folder-state-commit") else {
        return;
    };
    case.write("draft.txt", "draft\n");
    let state = case.capture();
    case.write("edit.txt", "changed\n");
    case.write("new.txt", "new\n");
    case.commit();
    is(
        &case.changes(&state),
        &[
            ("edit.txt", "one\ntwo\nthree\n", "changed\n"),
            ("new.txt", "-", "new\n"),
        ],
    );
}

#[test]
fn looking_leaves_the_repository_alone() {
    let Some(case) = Case::repo("folder-state-read-only") else {
        return;
    };
    case.write("keep.txt", "staged\n");
    case.run(&["add", "keep.txt"]);
    case.write("edit.txt", "mine\n");
    let look = || {
        let index = std::fs::read(case.dir.join(".git/index")).unwrap();
        let refs = case.run(&["for-each-ref"]);
        let objects = case.run(&["count-objects", "-v"]);
        (index, refs, objects, case.run(&["stash", "list"]))
    };
    let before = look();
    let state = case.capture();
    case.write("drop.txt", "agent\n");
    assert_eq!(state.changes().unwrap().len(), 1);
    assert_eq!(look(), before);
}

#[test]
fn a_file_that_was_already_there_is_not_called_new() {
    let Some(case) = Case::repo("folder-state-unignored") else {
        return;
    };
    case.write("secret.log", "mine\n");
    let state = case.capture();
    // 不再忽略以后，它看着像是新建的。
    case.write(".gitignore", "out/\n");
    is(
        &case.changes(&state),
        &[
            (".gitignore", "*.log\nout/\n", "out/\n"),
            ("secret.log", "?", "mine\n"),
        ],
    );
}

#[test]
fn a_file_written_while_looking_has_an_unknown_original() {
    let Some(case) = Case::repo("folder-state-late") else {
        return;
    };
    let since = SystemTime::now();
    std::thread::sleep(Duration::from_millis(30));
    case.write("edit.txt", "too early\n");
    let state = FolderState::capture(case.git.as_ref(), &case.dir, since).unwrap();
    is(&case.changes(&state), &[("edit.txt", "?", "too early\n")]);
}

#[test]
fn originals_come_back_with_the_line_ends_on_disk() {
    let Some(case) = Case::repo("folder-state-eol") else {
        return;
    };
    case.run(&["config", "core.autocrlf", "true"]);
    for name in ["edit.txt", "drop.txt"] {
        case.remove(name);
        case.run(&["checkout", "--", name]);
    }
    let state = case.capture();
    case.write("edit.txt", "one\r\nTWO\r\nthree\r\n");
    case.remove("drop.txt");
    // 磁盘上本来就是 `\n` 的文件，原文也照 `\n`。
    case.write("keep.txt", "kept\n");
    is(
        &case.changes(&state),
        &[
            ("drop.txt", "gone\r\nsoon\r\n", "-"),
            (
                "edit.txt",
                "one\r\ntwo\r\nthree\r\n",
                "one\r\nTWO\r\nthree\r\n",
            ),
            ("keep.txt", "keep\n", "kept\n"),
        ],
    );
}

#[test]
fn a_repository_without_commits_works_too() {
    let mut case = Case::plain("folder-state-unborn");
    let Ok(git) = Git::find(&Shell::default()) else {
        return;
    };
    case.git = Some(git);
    case.run(&["init", "-q", "-b", "main"]);
    case.write("a.txt", "a\n");
    let state = case.capture();
    case.write("a.txt", "b\n");
    case.write("b.txt", "new\n");
    case.commit();
    is(
        &case.changes(&state),
        &[("a.txt", "a\n", "b\n"), ("b.txt", "-", "new\n")],
    );
}

#[test]
fn a_plain_folder_is_read_whole_unless_it_is_large() {
    let case = Case::plain("folder-state-plain");
    case.write("a.txt", "a\n");
    case.write("b.txt", "b\n");
    case.write("c.txt", "c\n");
    case.write(".gitignore", "*.log\n");
    let state = case.capture();
    case.write("a.txt", "A\n");
    case.remove("b.txt");
    case.write("d.txt", "d\n");
    case.write("e.log", "ignored\n");
    is(
        &case.changes(&state),
        &[
            ("a.txt", "a\n", "A\n"),
            ("b.txt", "b\n", "-"),
            ("d.txt", "-", "d\n"),
        ],
    );
    for i in 0..=MAX_FILES {
        case.write(&format!("many/{i}"), "");
    }
    assert!(FolderState::capture(None, &case.dir, SystemTime::now()).is_none());
    assert!(state.changes().is_none());
}

/// 在 `WINC_TURN_REPO` 指的仓库里量一轮的额外耗时：
/// `cargo test -p winc-editor --release folder_state::tests::timing -- --ignored --nocapture`。
#[test]
#[ignore = "手动测量"]
fn timing() {
    let dir = std::env::var_os("WINC_TURN_REPO").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
        PathBuf::from,
    );
    let git = Git::find(&Shell::default()).unwrap();
    for _ in 0..5 {
        let at = Instant::now();
        let state = FolderState::capture(Some(&git), &dir, SystemTime::now()).unwrap();
        let captured = at.elapsed();
        let at = Instant::now();
        let changes = state.changes().unwrap().len();
        println!(
            "开始 {captured:?}，结束 {:?}，{changes} 个文件",
            at.elapsed()
        );
    }
}
