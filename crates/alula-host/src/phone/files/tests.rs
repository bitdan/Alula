use std::sync::Arc;

use super::*;
use crate::tasks::TaskInfo;
use crate::testing::{git as run, repo};
use crate::tools::Tools;
use alula_agent::chat::FileChange;

fn find_git() -> FindGit {
    let tools = Tools::default();
    Arc::new(move || tools.git().ok())
}

fn no_git() -> FindGit {
    Arc::new(|| None)
}

fn session(dir: &Path) -> Session {
    let mut session = Session::default();
    session.dir = dir.to_path_buf();
    session
}

/// Agent 把 `name` 从 `old` 改成了 `new`；`old` 为 `None` 是新建。
fn write(session: &mut Session, name: &str, old: Option<&str>, new: &str) {
    let path = session.dir.join(name);
    std::fs::write(&path, new).unwrap();
    session.files_changed(&[FileChange {
        path: path.display().to_string(),
        kind: if old.is_some() { "update" } else { "add" }.to_owned(),
        diff: unified(old.unwrap_or_default(), new),
        original: Some(old.unwrap_or_default().to_owned()),
        written: Some(new.to_owned()),
    }]);
}

type Row<'a> = (&'a str, Change, Option<(usize, usize)>);

fn rows(changes: &Changes) -> Vec<Row<'_>> {
    (changes.files.iter())
        .map(|file| (file.path.as_str(), file.change, file.lines))
        .collect()
}

fn diff(session: &Session, path: &str, git: &FindGit) -> Option<Result<String, Unseen>> {
    let found = Edits::of(session, path).diff(&session.phone_place(), path, git);
    found.map(|found| found.diff)
}

#[test]
fn diffs_have_context_and_line_numbers() {
    let old: String = (1..=20).map(|n| format!("{n}\n")).collect();
    let new = old.replace("\n5\n", "\nfive\n").replace("\n18\n", "\n");
    let text = unified(&old, &new);
    assert_eq!(
        text,
        "@@ -2,7 +2,7 @@\n 2\n 3\n 4\n-5\n+five\n 6\n 7\n 8\n@@ -15,6 +15,5 @@\n 15\n 16\n 17\n-18\n 19\n 20\n"
    );
    // 隔得近的合成一段，换行符的写法不算改动。
    let near = old
        .replace("\n5\n", "\nfive\n")
        .replace("\n9\n", "\nnine\n");
    assert_eq!(unified(&old, &near).matches("@@ -").count(), 1);
    assert_eq!(unified(&old, &old.replace('\n', "\r\n")), "");
    assert_eq!(
        unified("", "a\nb"),
        "@@ -0,0 +1,2 @@\n+a\n+b\n\\ No newline at end of file\n"
    );
    assert_eq!(unified("a\n", ""), "@@ -1,1 +0,0 @@\n-a\n");
}

/// 平常的会话：和桌面「改动」列表里的一样，目录外面的列出来但看不了。
#[test]
fn a_session_shows_the_changes_it_made() {
    let base = tempfile::tempdir().unwrap();
    let dir = base.path().join("work");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let mut chat = session(&dir);
    write(&mut chat, "src/a.rs", Some("a\nb\n"), "a\nB\n");
    write(&mut chat, "new.txt", None, "x\n");
    write(&mut chat, "gone.txt", None, "x\n");
    write(&mut chat, "../secret.txt", Some("old\n"), "new\n");
    std::fs::remove_file(dir.join("gone.txt")).unwrap();

    let git = no_git();
    let changes = Edits::all(&chat).list(&chat.phone_place(), &git);
    assert_eq!((changes.base.as_deref(), changes.more), (None, false));
    let shown = rows(&changes);
    assert_eq!(
        shown[..3],
        [
            ("src/a.rs", Change::Update, Some((1, 1))),
            ("new.txt", Change::Add, Some((1, 0))),
            ("gone.txt", Change::Delete, Some((1, 0))),
        ]
    );
    let outside = &changes.files[3];
    assert!(outside.outside && outside.path.ends_with("secret.txt"));
    assert_eq!(diff(&chat, &outside.path, &git), None);

    let text = "@@ -1,2 +1,2 @@\n a\n-b\n+B\n";
    assert_eq!(diff(&chat, "src/a.rs", &git), Some(Ok(text.to_owned())));
    // 列表里没有的不能看，写法不同也不行。
    std::fs::write(dir.join("b.txt"), "x").unwrap();
    for other in ["b.txt", "src/../src/a.rs", "../secret.txt"] {
        assert_eq!(diff(&chat, other, &git), None, "{other}");
    }

    // 没有原文的说明白，不当成没改过。
    chat.changes[0].original = None;
    assert_eq!(diff(&chat, "src/a.rs", &git), Some(Err(Unseen::Unknown)));
    std::fs::write(dir.join("new.txt"), b"\0\x01").unwrap();
    assert_eq!(diff(&chat, "new.txt", &git), Some(Err(Unseen::Binary)));
}

/// 工作树任务和建任务时的分支比：提交过的、没提交的和未跟踪的都算，分支后来往前走的不算。
#[test]
fn a_worktree_task_is_compared_with_the_branch_it_came_from() {
    let base = tempfile::tempdir().unwrap();
    let main = repo(base.path());
    std::fs::write(main.join("b"), "1\n2\n3\n4\n").unwrap();
    run(&main, &["add", "."]);
    run(&main, &["commit", "-qm", "more"]);
    let tree = main.with_file_name("tree");
    let place = tree.to_str().unwrap();
    run(&main, &["worktree", "add", "-q", "-b", "agent/x", place]);
    std::fs::write(tree.join("a"), "two\n").unwrap();
    run(&tree, &["commit", "-qam", "work"]);
    std::fs::write(tree.join("a"), "two\nthree\n").unwrap();
    std::fs::rename(tree.join("b"), tree.join("c")).unwrap();
    run(&tree, &["add", "-A"]);
    std::fs::create_dir(tree.join("sub")).unwrap();
    std::fs::write(tree.join("sub/new"), "x\ny").unwrap();
    std::fs::write(tree.join("pic"), b"\0\x01").unwrap();
    std::fs::write(main.join("later"), "x\n").unwrap();
    run(&main, &["add", "."]);
    run(&main, &["commit", "-qm", "later"]);

    // 重启以后：没有记下的改动，只有任务的信息。
    let mut chat = session(&tree);
    chat.task = Some(TaskInfo {
        repo: main.clone(),
        branch: "agent/x".into(),
        base: "main".into(),
    });
    let git = find_git();
    let list = |chat: &Session| Edits::all(chat).list(&chat.phone_place(), &git);
    let changes = list(&chat);
    assert_eq!(changes.base.as_deref(), Some("main"));
    assert_eq!(
        rows(&changes),
        [
            ("a", Change::Update, Some((2, 1))),
            ("c", Change::Update, Some((0, 0))),
            ("pic", Change::Add, None),
            ("sub/new", Change::Add, Some((2, 0))),
        ]
    );
    assert_eq!(changes.files[1].from.as_deref(), Some("b"));
    let text = "@@ -1,1 +1,2 @@\n-one\n+two\n+three\n";
    assert_eq!(diff(&chat, "a", &git), Some(Ok(text.to_owned())));
    assert_eq!(diff(&chat, "c", &git), Some(Ok(String::new())));
    assert_eq!(diff(&chat, "pic", &git), Some(Err(Unseen::Binary)));
    assert!(
        diff(&chat, "sub/new", &git)
            .unwrap()
            .unwrap()
            .contains("+y")
    );
    assert_eq!(diff(&chat, "later", &git), None);

    // 在子目录里做的：上面的文件也看得到，工作树外面的不行。
    chat.dir = tree.join("sub");
    let changes = list(&chat);
    let paths: Vec<&str> = changes.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["../a", "../c", "../pic", "new"]);
    assert_eq!(diff(&chat, "../a", &git), Some(Ok(text.to_owned())));
    assert!(chat.phone_place().read("../a").is_some());
    assert!(chat.phone_place().read("../../repo/a").is_none());

    // 没有 `git`，或者从分离的提交建的：照会话记下的。
    assert_eq!(
        Edits::all(&chat).list(&chat.phone_place(), &no_git()).base,
        None
    );
    chat.task.as_mut().unwrap().base = "HEAD".into();
    assert_eq!(list(&chat), Changes::default());
}

#[test]
fn files_are_read_up_to_the_limit() {
    let base = tempfile::tempdir().unwrap();
    let dir = base.path().join("work");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(base.path().join("secret.txt"), "x").unwrap();
    let place = session(&dir).phone_place();
    let read = |name: &str, bytes: &[u8]| {
        std::fs::write(dir.join(name), bytes).unwrap();
        let file = place.read(name).unwrap();
        (file.text, file.size, file.cut)
    };
    assert_eq!(
        read("a", b"\xef\xbb\xbfhi\n"),
        (Ok("hi\n".into()), 6, false)
    );
    assert_eq!(read("empty", b""), (Ok(String::new()), 0, false));
    assert_eq!(read("bin", b"a\0b"), (Err(Unseen::Binary), 3, false));
    assert_eq!(read("gbk", b"\xc4\xe3\n"), (Err(Unseen::Binary), 3, false));
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let bytes = data_encoding::BASE64.decode(png.as_bytes()).unwrap();
    assert_eq!(read("ready.png", &bytes).0, Err(Unseen::Binary));
    let plain = "BMP is a file format for raster images";
    assert_eq!(read("readme", plain.as_bytes()).0.unwrap(), plain);
    let mut oversized = bytes.clone();
    oversized.resize(winc_backend::fs::MAX_READ as usize + 1, 0);
    assert_eq!(read("large.png", &oversized).0, Err(Unseen::Large));
    assert_eq!(
        place.read("ready.png").unwrap().preview.as_deref(),
        Some(png)
    );
    assert!(place.read("bin").unwrap().preview.is_none());
    // 正好截在一个字的中间。
    let long = format!("a{}", "字".repeat(FILE_TEXT / 3 + 10));
    let (text, size, cut) = read("long", long.as_bytes());
    let text = text.unwrap();
    assert!(cut && long.starts_with(&text) && text.len() > FILE_TEXT - 4);
    assert_eq!(size, long.len() as u64);

    let secret = base.path().join("secret.txt");
    for outside in ["../secret.txt", secret.to_str().unwrap(), "nothing", "."] {
        assert_eq!(place.read(outside), None, "{outside}");
    }
}
