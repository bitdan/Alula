//! 只看排了什么、告诉了什么；真的去改的请求由 `alula_agent` 的测试核对。

use super::*;
use crate::app::agent::chat::EntryKind;
use crate::app::agent::chat::records::{SessionCommand, SessionTarget};
use crate::app::agent::chat::saved;
use crate::app::agent::hub::tests::opened;
use crate::app::input::context_menu::MenuCommand;
use crate::winc::{Winc, WindowKey};
use alula_agent::chat::Backend;
use alula_agent::chat::Event;
use alula_agent::sessions::Change;

/// 一段问过问题、停下了的会话 `one`。
fn setup(backend: Backend) -> (tempfile::TempDir, Winc, WindowKey) {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut winc = Winc::new(None, None);
    let key = winc.add_detached(opened(dir.path()));
    let app = winc.app(key);
    app.sync_agent_folder();
    app.load_agent_saved();
    let mut chat = app.agent.chat.get_mut();
    chat.backend = backend;
    chat.session = Some("one".into());
    chat.push_for_test(EntryKind::User, "修复登录超时");
    saved::remember(&chat, None);
    drop(chat);
    app.refresh_agent_records();
    (dir, winc, key)
}

/// 处理完事件后排着的改动。
fn waiting(winc: &mut Winc, key: WindowKey) -> Vec<Change> {
    winc.settle_for_test();
    let hub = winc.app(key).link.shared.agents.borrow();
    (hub.syncs.waiting.iter().map(|j| j.change.clone())).collect()
}

#[test]
fn the_users_name_goes_to_codex_and_beats_the_one_codex_makes_up() {
    let (_dir, mut winc, key) = setup(Backend::Codex);
    let mut chat = winc.app(key).agent.chat.get_mut();
    chat.apply(Event::SessionTitle("Codex 起的".into()));
    assert_eq!(chat.title().as_deref(), Some("Codex 起的"));
    assert_eq!(
        saved::Saved::load().sessions[0].title,
        "Codex 起的",
        "记录里的标题一起换"
    );
    chat.rename("我的名字");
    chat.apply(Event::SessionTitle("Codex 又起的".into()));
    assert_eq!(chat.title().as_deref(), Some("我的名字"));
    let renamed = |name: &str| vec![Change::Rename(name.into())];
    drop(chat);
    assert_eq!(waiting(&mut winc, key), renamed("我的名字"));
    // 没再改就不再排。
    winc.app(key).link.shared.agents.borrow_mut().syncs = Queue::default();
    assert!(waiting(&mut winc, key).is_empty());

    // 重新打开时 Codex 报回来的就是这个名字：去掉名字以后不能又显示它。
    let mut chat = winc.app(key).agent.chat.get_mut();
    chat.apply(Event::SessionTitle("我的名字".into()));
    chat.rename("  ");
    assert_eq!(chat.title().as_deref(), Some("Codex 又起的"));
    drop(chat);
    // Codex 不收空的名字，给它现在显示的标题。
    assert_eq!(waiting(&mut winc, key), renamed("Codex 又起的"));
    saved::use_file_for_test(None);
}

#[test]
fn a_name_waits_until_the_session_exists_and_the_last_one_wins() {
    let (_dir, mut winc, key) = setup(Backend::Codex);
    let mut chat = winc.app(key).agent.chat.get_mut();
    chat.session = None;
    chat.restore = crate::app::agent::chat::Restore::Nothing;
    chat.rename("早起的名字");
    drop(chat);
    assert!(waiting(&mut winc, key).is_empty(), "还没有编号");
    winc.app(key).agent.chat.get_mut().session = Some("one".into());
    assert_eq!(
        waiting(&mut winc, key),
        [Change::Rename("早起的名字".into())]
    );
    winc.app(key).agent.chat.get_mut().rename("后来的名字");
    assert_eq!(
        waiting(&mut winc, key),
        [Change::Rename("后来的名字".into())]
    );
    saved::use_file_for_test(None);
}

#[test]
fn only_what_the_user_archives_is_synced_in_order() {
    let (_dir, mut winc, key) = setup(Backend::Codex);
    let app = winc.app(key);
    let row = app.agent.chat.get().row(Some(key.into()));
    app.archive_task(&row);
    assert_eq!(saved::archived(Backend::Codex, "one"), Some(true));
    assert_eq!(waiting(&mut winc, key), [Change::Archive(true)]);

    let app = winc.app(key);
    app.refresh_agent_records();
    let target = SessionTarget {
        backend: Backend::Codex,
        session: "one".into(),
    };
    app.rename_agent_record(Backend::Codex, "one", "名字");
    app.run_agent_session_menu(
        MenuCommand::AgentSession(SessionCommand::Archive(false)),
        target,
    );
    assert_eq!(
        waiting(&mut winc, key),
        [Change::Rename("名字".into()), Change::Archive(false)],
        "归档还没做，由取消归档代替"
    );

    // 一次只做一项；正在永久删除的不做。
    let app = winc.app(key);
    let mut hub = app.link.shared.agents.borrow_mut();
    let job = hub.next_sync().unwrap();
    assert_eq!(job.change, Change::Rename("名字".into()));
    assert!(hub.next_sync().is_none());
    assert!(hub.synced(&job, Ok(())).is_none());
    hub.deleting.push((Backend::Codex, "one".into()));
    assert!(hub.next_sync().is_none() && hub.syncs.waiting.is_empty());
    drop(hub);
    saved::use_file_for_test(None);
}

#[test]
fn a_failure_says_which_side_changed_and_reopening_undoes_a_late_archive() {
    let (_dir, mut winc, key) = setup(Backend::Codex);
    let job = |change| Job {
        backend: Backend::Codex,
        session: "one".into(),
        change,
    };
    let app = winc.app(key);
    let mut hub = app.link.shared.agents.borrow_mut();
    let mut said = Vec::new();
    for change in [
        Change::Rename("x".into()),
        Change::Archive(true),
        Change::Archive(false),
    ] {
        let (_, message) = hub
            .synced(&job(change), Err("active writer".into()))
            .unwrap();
        assert!(message.contains("Codex") && message.contains("active writer"));
        said.push(message);
    }
    said.dedup();
    assert_eq!(said.len(), 3);
    assert!(hub.syncs.waiting.is_empty());
    // 做完时本地已经不是归档的了。
    assert!(hub.synced(&job(Change::Archive(true)), Ok(())).is_none());
    assert_eq!(hub.syncs.waiting[0].change, Change::Archive(false));
    drop(hub);
    saved::use_file_for_test(None);
}

#[test]
fn agents_without_a_way_to_sync_are_left_alone() {
    for backend in [Backend::Claude, Backend::Antigravity] {
        let (_dir, mut winc, key) = setup(backend);
        let app = winc.app(key);
        app.agent.chat.get_mut().rename("名字");
        let row = app.agent.chat.get().row(Some(key.into()));
        app.archive_task(&row);
        assert!(waiting(&mut winc, key).is_empty(), "{backend:?}");
        saved::use_file_for_test(None);
    }
}
