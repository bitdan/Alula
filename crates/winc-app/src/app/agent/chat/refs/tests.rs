use super::*;
use crate::app::agent::chat::EntryKind;
use crate::app::agent::hub::tests::opened;

fn file(path: &str, lines: Option<(usize, usize)>) -> Option<Reference> {
    Some(Reference::File {
        path: path.into(),
        lines,
    })
}

#[test]
fn paths_and_line_numbers_are_recognised() {
    assert_eq!(parse_file("src/a.rs"), file("src/a.rs", None));
    assert_eq!(parse_file("src/a.rs:12"), file("src/a.rs", Some((12, 12))));
    assert_eq!(parse_file("a.rs:12-30"), file("a.rs", Some((12, 30))));
    assert_eq!(parse_file("a.rs:12:5"), file("a.rs", Some((12, 12))));
    assert_eq!(parse_file("a.rs#L3-L9"), file("a.rs", Some((3, 9))));
    let drive = parse_file(r"F:\app\a.rs:7");
    assert_eq!(drive, file(r"F:\app\a.rs", Some((7, 7))));
    for other in [
        "cargo", "1.5", "a::b", "f(x.y)?", "--a.rs", "x: y.rs", "*.rs", "a.rs:0x", "", "src/",
    ] {
        assert_eq!(parse_file(other), None, "{other}");
    }
    let url = Reference::Url("https://x.dev/a.rs".into());
    assert_eq!(parse_link("https://x.dev/a.rs"), Some(url));
    assert_eq!(parse_link("./my%20a.rs#L2"), file("my a.rs", Some((2, 2))));
    assert_eq!(parse_link("javascript:alert(1)"), None);
}

#[test]
fn words_split_references_out_and_keep_the_text() {
    let text = "见 src/a.rs:12，然后 (b.rs). 1.5 倍 https://x.dev/y, 完";
    let found = words(text);
    let joined: String = found.iter().map(|(t, _)| *t).collect();
    assert_eq!(joined, text);
    let refs: Vec<&str> = (found.iter())
        .filter(|(_, r)| r.is_some())
        .map(|(t, _)| *t)
        .collect();
    assert_eq!(refs, ["src/a.rs:12", "b.rs", "https://x.dev/y"]);
}

#[test]
fn only_files_inside_the_folder_resolve() {
    let base = tempfile::tempdir().unwrap();
    let dir = base.path().join("repo");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/a.rs"), "x").unwrap();
    std::fs::write(base.path().join("secret.txt"), "x").unwrap();
    assert!(resolve(&dir, "src/a.rs").is_some());
    assert!(resolve(&dir, "src/../src/./a.rs").is_some());
    let full = dir.join("src").join("a.rs");
    assert!(resolve(&dir, full.to_str().unwrap()).is_some());
    for outside in [
        "src",
        "src/b.rs",
        "../secret.txt",
        r"\\no-such-host\c$\a.rs",
    ] {
        assert!(resolve(&dir, outside).is_none(), "{outside}");
    }
    let secret = base.path().join("secret.txt");
    assert!(resolve(&dir, secret.to_str().unwrap()).is_none());
}

#[test]
fn clicking_a_reference_opens_the_file_at_the_line() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.rs"), "one\ntwo\nthree\nfour\n").unwrap();
    let mut app = opened(dir.path());
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    let text = "看 `a.rs:2-3` 和 missing.rs";
    app.agent
        .chat
        .get_mut()
        .push_for_test(EntryKind::Agent, text);
    crate::app::snapshot::shoot_if_asked(&mut app, "agent-refs");
    let seen = app.agent.view.seen_refs.clone();
    assert_eq!(seen.len(), 2);
    let center = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let (x, y) = center(seen[1].0);
    assert!(app.agent_ref_at(x, y).is_none(), "不存在的点不动");

    crate::app::snapshot::shoot_if_asked(&mut app, "agent-refs");
    let (x, y) = center(seen[0].0);
    assert!(app.agent_ref_at(x, y).is_some());
    app.pointer.mouse = (x, y);
    assert!(app.click_agent_chat(x, y));
    assert!(app.editor.active().is_none_or(|d| d.path.is_none()));
    app.release_agent_text();
    while (app.editor.active()).is_some_and(winc_editor::Document::is_pending) {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.poll_loads();
    }
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(&*dir.path().join("a.rs")));
    let text = doc.text().rope().unwrap().to_string();
    let chosen: String = (text.chars())
        .skip(doc.selection.from())
        .take(doc.selection.to() - doc.selection.from())
        .collect();
    assert_eq!(chosen, "two\nthree");
}

#[test]
fn files_the_agent_creates_later_are_looked_up_again() {
    let mut refs = Refs::default();
    refs.known.insert("new.rs".into(), None);
    refs.known.insert("old.rs".into(), Some("old.rs".into()));
    refs.forget_missing();
    assert!(!refs.known.contains_key("new.rs") && refs.file("old.rs").is_some());
}

#[test]
fn another_worktree_does_not_inherit_the_files_found_before() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(one.path().join("a.rs"), "x").unwrap();
    let mut app = opened(one.path());
    app.agent.chat.get_mut().saved_loaded = true;
    app.agent.chat.get_mut().dir = one.path().to_path_buf();
    app.show_agent_chat_tab();
    app.agent
        .chat
        .get_mut()
        .push_for_test(EntryKind::Agent, "a.rs");
    crate::app::snapshot::shoot_if_asked(&mut app, "agent-refs-one");
    assert!(app.agent.view.refs.file("a.rs").is_some());

    app.agent.chat.get_mut().dir = two.path().to_path_buf();
    app.check_agent_refs();
    assert!(app.agent.view.refs.file("a.rs").is_none());
}
