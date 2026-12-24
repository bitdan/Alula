//! 没有窗口时丢弃改动：文件被改过就不写，可能由命令改的要先同意。

use std::fs;

use alula_agent::chat::FileChange;

use super::*;

fn edited(path: &Path, before: &str, after: &str) -> Session {
    fs::write(path, after).unwrap();
    let mut session = Session {
        dir: path.parent().unwrap().to_path_buf(),
        ..Session::default()
    };
    session.files_changed(&[FileChange {
        path: path.display().to_string(),
        kind: "update".into(),
        original: Some(before.into()),
        written: Some(after.into()),
        diff: String::new(),
    }]);
    session
}

#[test]
fn a_file_changed_since_is_not_written() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.txt");
    let mut session = edited(&path, "before", "agent");
    fs::write(&path, "human").unwrap();
    let name = "a.txt".to_owned();
    assert_eq!(
        session.discard_change(0, true, |_| false),
        Err(Kept::Changed(name.clone()))
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "human");
    assert_eq!(session.changes.len(), 1);

    // 磁盘上没变，但编辑器里有没保存的。
    fs::write(&path, "agent").unwrap();
    let refused = session.discard_change(0, true, |p| p == path);
    assert_eq!(refused, Err(Kept::Unsaved(name)));
    assert_eq!(fs::read_to_string(&path).unwrap(), "agent");

    assert_eq!(session.discard_change(0, false, |_| false), Ok(()));
    assert_eq!(fs::read_to_string(&path).unwrap(), "before");
    assert_eq!(session.discard_change(0, false, |_| false), Err(Kept::Gone));
}

#[test]
fn what_a_command_may_have_changed_needs_consent_and_mixed_ones_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.txt");
    let mut session = edited(&path, "before", "agent");
    session.changes[0].doubt = Doubt::Guessed;
    assert!(session.discard_changes(|_| false).is_empty());
    assert_eq!(session.guessed_changes(), 1);
    assert!(matches!(
        session.discard_change(0, false, |_| false),
        Err(Kept::Guessed(_))
    ));
    session.changes[0].doubt = Doubt::Mixed;
    let refused = session.discard_change(0, true, |_| false).unwrap_err();
    assert!(matches!(refused, Kept::Mixed(_)) && refused.text().contains("a.txt"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "agent");
    session.changes[0].doubt = Doubt::Guessed;
    assert_eq!(session.discard_change(0, true, |_| false), Ok(()));
    assert_eq!(fs::read_to_string(&path).unwrap(), "before");
}
