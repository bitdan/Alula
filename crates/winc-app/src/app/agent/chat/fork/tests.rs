use super::super::{
    EntryKind, MenuKind,
    records::{SessionCommand, SessionTarget},
    saved::{self, Saved},
};
use super::*;
use crate::app::App;
use crate::app::agent::chat::Session;
use crate::app::agent::tasks::{TaskInfo, TaskState};
use crate::app::agent::{hub::tests::opened, tasks::TaskCommand};
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};
use crate::app::snapshot::shoot_if_asked;
use crate::winc::Winc;
use alula_agent::chat::{Backend, Settings};
use alula_agent::chat::{Event, Past};
use winc_i18n::t;
use winit::keyboard::Key;

fn setup() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut app = opened(dir.path());
    app.sync_agent_folder();
    app.load_agent_saved();
    let mut chat = app.agent.chat.get_mut();
    chat.session = Some("original".into());
    chat.push_for_test(EntryKind::User, "修复登录超时");
    let backend = chat.backend;
    chat.settings.insert(
        backend,
        Settings {
            model: Some("test-model".into()),
            mode: Some("plan".into()),
            effort: Some("high".into()),
        },
    );
    chat.task = Some(TaskInfo {
        repo: dir.path().into(),
        base: "main".into(),
        branch: "agent/login".into(),
    });
    saved::remember(&chat, None);
    drop(chat);
    app.refresh_agent_records();
    (dir, app)
}

#[test]
fn source_survives_pending_failure_retry_and_new_identity() {
    let (dir, mut app) = setup();
    app.new_agent_session();
    let backend = app.agent.chat.get().backend;
    saved::edit(backend, "original", |r| {
        r.pinned = true;
        r.unread = true;
        r.archived = true;
    });
    let original = Saved::load().sessions.remove(0);
    let before = std::fs::read(dir.path().join("chat.json")).unwrap();
    // 只留下记录，模拟重启后的归档页。
    app.link.shared.agents.borrow_mut().parked.clear();
    app.fork_record(&original);
    let mut chat = app.agent.chat.get_mut();
    let title = fork_title(&original.title);
    assert_eq!(chat.title(), Some(title.clone()));
    assert_eq!(fork_title(&title), title);
    assert_eq!(chat.task, original.task);
    assert_eq!(Some(&chat.settings()), original.settings.as_deref());
    assert!(chat.record_id().is_none());
    assert!(chat.row(None).session.is_none());
    assert_eq!(chat.pending_fork(), Some("original"));
    assert_eq!(chat.restart_id(), None);
    chat.rename("独立名字");
    drop(chat);
    app.agent_chat_event(Event::OpenFailed("unsupported".into()));
    assert!(app.agent.chat.get().flow.failed);
    assert!(
        app.agent
            .chat
            .get()
            .entries
            .last()
            .unwrap()
            .text
            .contains("unsupported")
    );
    app.agent_chat_event(Event::Exited(None));
    app.agent_chat_event(Event::Session("original".into()));
    assert_eq!(app.agent.chat.get().pending_fork(), Some("original"));
    assert!(app.agent.chat.get().record_id().is_none());
    assert_eq!(before, std::fs::read(dir.path().join("chat.json")).unwrap());
    app.agent_chat_event(Event::Session("child".into()));
    let mut chat = app.agent.chat.get_mut();
    chat.stop();
    assert_eq!(chat.restart_id(), Some("child"));
    assert_eq!(chat.pending_fork(), None);
    let rows = Saved::load().sessions;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1], original);
    assert_eq!(rows[0].session, "child");
    assert_eq!(rows[0].name.as_deref(), Some("独立名字"));
    assert!(!rows[0].pinned && !rows[0].unread && !rows[0].archived);
    assert_eq!(rows[0].task, original.task);
    saved::use_file_for_test(None);
}

#[test]
fn live_fork_parks_original_and_archive_is_independent() {
    let (_dir, mut app) = setup();
    let source = app.agent.chat.get().row(None);
    let original = Saved::load().sessions.remove(0);
    app.fork_task(&source);
    assert_eq!(
        app.link.shared.agents.borrow().parked().next().unwrap().id,
        source.id
    );
    app.agent_chat_event(Event::History(vec![Past::User("旧问题".into())]));
    app.agent_chat_event(Event::Session("child".into()));
    let child = app.agent.chat.get().row(None);
    assert_eq!(child.title, fork_title(&source.title));
    app.link.shared.agents.borrow_mut().overview.sessions = vec![child.clone(), source.clone()];
    app.refresh_agent_records();
    app.run_agent_task_menu(MenuCommand::AgentTask(TaskCommand::Archive), child.id);
    let rows = Saved::load().sessions;
    assert!(rows[0].archived);
    assert_eq!(rows[1], original);
    assert!(
        app.link
            .shared
            .agents
            .borrow()
            .parked()
            .any(|s| s.id == source.id)
    );
    saved::use_file_for_test(None);
}

#[test]
fn fork_routes_to_project_and_rejects_a_missing_directory() {
    let (dir, app) = setup();
    let elsewhere = tempfile::tempdir().unwrap();
    let mut record = Saved::load().sessions.remove(0);
    let mut w = Winc::new(None, None);
    let key = w.add_detached(app);
    record.dir = elsewhere.path().to_string_lossy().into_owned();
    w.app(key).config.terminal_enabled = Some(false);
    w.app(key)
        .session_directory_action(SessionCommand::Terminal, elsewhere.path());
    assert_eq!(
        w.app(key).opened_terminal.as_deref(),
        Some(elsewhere.path())
    );
    w.app(key).fork_record(&record);
    let other = w.add_detached(opened(elsewhere.path()));
    w.settle_for_test();
    assert_eq!(
        w.app(other).agent.chat.get().pending_fork(),
        Some("original")
    );
    record.dir = dir.path().join("missing").to_string_lossy().into_owned();
    w.app(key).fork_record(&record);
    assert!(w.app(key).notices.top().unwrap().text.contains("missing"));
    assert!(w.app(key).link.shared.agents.borrow().actions.is_empty());
    assert_eq!(w.app(key).agent.chat.get().record_id(), Some("original"));
    saved::use_file_for_test(None);
}

fn target() -> SessionTarget {
    SessionTarget {
        backend: Backend::Claude,
        session: "original".into(),
    }
}

#[test]
fn session_keys_and_menus() {
    use crate::app::input::context_menu::PopupRow;
    let (_dir, mut app) = setup();
    app.show_agent_chat_tab();
    app.show_agent_tasks();
    app.relayout();
    let mut row = app.agent.chat.get().row(None);
    let id = row.id;
    let at = (110., 120.);
    let press =
        |app: &mut App, key: &str| assert!(app.popup_logical_key(&Key::Character(key.into())));
    let keys = |app: &App| -> Vec<String> {
        app.popup().unwrap().levels[0]
            .rows
            .iter()
            .filter_map(|row| match row {
                PopupRow::Item { key, .. } if !key.is_empty() => Some(key.clone()),
                _ => None,
            })
            .collect()
    };
    app.link.shared.agents.borrow_mut().overview.sessions = vec![row.clone()];
    app.open_context_menu(MenuTarget::AgentTask(id), at);
    assert_eq!(keys(&app), ["P", "U", "R", "F", "A"]);
    shoot_if_asked(&mut app, "agent-menu-live");
    // 依次经过 PR、打开，到「打开方式」。
    for key in [
        winit::keyboard::NamedKey::ArrowDown,
        winit::keyboard::NamedKey::ArrowDown,
        winit::keyboard::NamedKey::ArrowDown,
        winit::keyboard::NamedKey::ArrowRight,
    ] {
        app.popup_logical_key(&Key::Named(key));
    }
    assert_eq!(app.popup().unwrap().levels.len(), 2);
    shoot_if_asked(&mut app, "agent-menu-open-in");
    app.dismiss_popup();
    app.run_agent_task_menu(MenuCommand::AgentTask(TaskCommand::CopyId), id);
    assert_eq!(app.clipboard_text().as_deref(), Some("original"));
    app.toggle_agent_menu(MenuKind::More, cpui_render::Rect::new(540., 112., 24., 24.));
    shoot_if_asked(&mut app, "agent-menu-panel");
    app.close_agent_menu();
    for state in [TaskState::Running, TaskState::Asking, TaskState::Preparing] {
        row.state = state;
        app.link.shared.agents.borrow_mut().overview.sessions = vec![row.clone()];
        app.open_context_menu(MenuTarget::AgentTask(id), at);
        press(&mut app, "f");
        press(&mut app, "A");
        assert!(app.popup().is_some());
        assert_eq!(app.agent.chat.get().id, id);
        app.dismiss_popup();
    }
    app.link
        .shared
        .agents
        .borrow_mut()
        .overview
        .sessions
        .clear();
    app.new_agent_session();
    app.link.shared.agents.borrow_mut().parked.clear();
    let show = |app: &mut App| {
        app.refresh_agent_records();
        app.open_context_menu(MenuTarget::AgentSession(target()), at);
    };
    show(&mut app);
    assert_eq!(keys(&app), ["P", "U", "R", "F", "A"]);
    shoot_if_asked(&mut app, "agent-menu-saved");
    press(&mut app, "p");
    assert!(Saved::load().sessions[0].pinned);
    show(&mut app);
    press(&mut app, "u");
    assert!(Saved::load().sessions[0].unread);
    show(&mut app);
    press(&mut app, "a");
    assert!(Saved::load().sessions[0].archived);
    app.open_agent_line(&crate::app::agent::tasks::Line::Archived(1, false));
    show(&mut app);
    // 收藏过的归档以后仍能取消。
    assert_eq!(keys(&app), ["P", "R", "F", "A"]);
    shoot_if_asked(&mut app, "agent-menu-archived");
    press(&mut app, "A");
    app.reset_session_page();
    assert!(!Saved::load().sessions[0].archived);
    app.clipboard.copied = None;
    app.run_agent_session_menu(MenuCommand::AgentSession(SessionCommand::CopyId), target());
    assert_eq!(app.clipboard_text().as_deref(), Some("original"));
    show(&mut app);
    press(&mut app, "f");
    assert_eq!(app.agent.chat.get().pending_fork(), Some("original"));
    saved::use_file_for_test(None);
}

#[test]
fn every_backend_can_be_favorited_from_the_more_menu() {
    use crate::app::agent::chat::handoff::MoreAction;
    use crate::app::agent::tasks::Line;
    let (_dir, mut app) = setup();
    let pick = |app: &mut App| {
        let chat = app.agent.chat.get();
        let at = (chat.more_rows().iter())
            .position(|a| *a == MoreAction::Pin)
            .unwrap();
        let item = chat.more_items().swap_remove(at);
        drop(chat);
        app.pick_more(at);
        (item.label, item.disabled)
    };
    for backend in Backend::ALL {
        let id = format!("fav-{}", backend.name());
        let mut chat = app.agent.chat.get_mut();
        chat.backend = backend;
        chat.session = Some(id.clone());
        drop(chat);
        // 还没有记录时点不了。
        assert!(pick(&mut app).1);
        saved::remember(&app.agent.chat.get(), None);
        assert_eq!(pick(&mut app), (t!("agent-session-pin").into(), false));
        // 从文件重新读出来，和重启后一样。
        let saved = |id: &str| (Saved::load().sessions.into_iter()).find(|r| r.session == id);
        assert!(saved(&id).unwrap().pinned);

        // 开着的和只有记录的行都带星标，排在最前面。
        let row = app.agent.chat.get().row(None);
        app.link.shared.agents.borrow_mut().overview.sessions = vec![row];
        app.refresh_agent_records();
        let lines = app.agent_session_lines();
        assert!(matches!(&lines[..2], [Line::Pinned(1), Line::Live(l)] if l.pinned));
        app.link
            .shared
            .agents
            .borrow_mut()
            .overview
            .sessions
            .clear();
        let lines = app.agent_session_lines();
        assert!(matches!(&lines[..2], [Line::Pinned(1), Line::Saved(s)] if s.record.pinned));

        assert_eq!(pick(&mut app), (t!("agent-session-unpin").into(), false));
        assert!(!saved(&id).unwrap().pinned);
    }
    saved::use_file_for_test(None);
}

#[test]
fn every_backend_offers_fork() {
    let (_dir, mut app) = setup();
    for backend in Backend::ALL {
        let mut chat = app.agent.chat.get_mut();
        chat.backend = backend;
        let row = chat.row(None);
        drop(chat);
        app.link.shared.agents.borrow_mut().overview.sessions = vec![row.clone()];
        let live = app.agent_task_menu(row.id);
        assert!(live.iter().any(|item| matches!(
            item,
            MenuEntry::Item(MenuCommand::AgentTask(TaskCommand::Fork), true)
        )));
        app.agent.tasks.records.list[0].backend = backend;
        let menu = app.agent_session_context_menu(&SessionTarget {
            backend,
            ..target()
        });
        assert!(menu.iter().any(|item| matches!(
            item,
            MenuEntry::Item(MenuCommand::AgentSession(SessionCommand::Fork), true)
        )));
        let has_fork = |s: &Session| {
            s.more_items()
                .iter()
                .any(|i| i.label == t!("agent-session-fork"))
        };
        assert!(has_fork(&app.agent.chat.get()));
        app.agent.chat.get_mut().side = true;
        assert!(!has_fork(&app.agent.chat.get()));
        app.agent.chat.get_mut().side = false;
    }
    saved::use_file_for_test(None);
}

#[test]
fn antigravity_rows_can_be_forked_without_touching_the_original() {
    let (_dir, mut app) = setup();
    let mut chat = app.agent.chat.get_mut();
    chat.backend = Backend::Antigravity;
    saved::remember(&chat, None);
    saved::edit(Backend::Claude, "original", |r| r.archived = true);
    drop(chat);
    app.refresh_agent_records();
    let source = app.agent.chat.get().row(None);
    assert!(source.can_fork());
    let before = Saved::load().sessions;
    let original = before
        .iter()
        .find(|r| r.backend == Backend::Antigravity)
        .unwrap();
    app.fork_task(&source);
    let chat = app.agent.chat.get_mut();
    assert_eq!(chat.backend, Backend::Antigravity);
    assert_eq!(chat.pending_fork(), Some("original"));
    assert_eq!(chat.record_id(), None);
    drop(chat);
    app.agent_chat_event(Event::History(vec![Past::User("修复登录超时".into())]));
    app.agent_chat_event(Event::Session("child".into()));
    assert_eq!(app.agent.chat.get().record_id(), Some("child"));
    assert_eq!(app.agent.chat.get().pending_fork(), None);
    let rows = Saved::load().sessions;
    assert_eq!(rows[0].session, "child");
    assert_eq!(rows[0].backend, Backend::Antigravity);
    assert!(rows.contains(original), "原记录原样保留");
    saved::use_file_for_test(None);
}

#[test]
fn a_fork_of_a_leading_session_is_told_that_leading_is_off() {
    use alula_agent::chat::{Input, LeadNote};
    let (_dir, mut app) = setup();
    let input = [Input::Text("继续".into())];
    let plain = Saved::load().sessions.remove(0);
    app.fork_record(&plain);
    assert_eq!(app.agent.chat.get().lead_note(&input), None);
    saved::edit(Backend::Claude, "original", |r| {
        r.leads = true;
        r.announced = true;
    });
    let leading = Saved::load().sessions.remove(0);
    app.fork_record(&leading);
    let mut chat = app.agent.chat.get_mut();
    assert!(!chat.links.leads && chat.pending_fork().is_some());
    assert_eq!(chat.restart_id(), None);
    assert_eq!(chat.lead_note(&input), Some(LeadNote::Disabled));
    chat.note_sent(LeadNote::Disabled);
    assert_eq!(chat.lead_note(&input), None);
    assert!(Saved::load().sessions[0].announced, "原会话不受影响");
    saved::use_file_for_test(None);
}
