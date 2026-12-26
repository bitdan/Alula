use crate::app::App;
use crate::app::agent::chat::Restore;
use crate::app::agent::chat::saved;
use crate::app::agent::tasks::{TaskRow, TaskState};
use crate::app::agent::{chat::EntryKind, hub::tests::opened, tasks::Line};
use crate::winc::Winc;

#[test]
fn only_seen_idle_sessions_with_known_age_expire() {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut w = Winc::new(None, None);
    let key = w.add_detached(opened(dir.path()));
    let app = w.app(key);
    app.sync_agent_folder();
    let mut chat = app.agent.chat.get_mut();
    chat.session = Some("x".into());
    chat.push_for_test(EntryKind::User, "hello");
    saved::remember(&chat, None);
    let mut r = saved::Saved::load().sessions.remove(0);
    r.updated = 1;
    let now = 86402;
    assert!(!r.expired(now, 0, &[]));
    assert!(!r.expired(now - 1, 1, &[]));
    assert!(!r.expired(now, 1, &[chat.row(Some(key.into()))]));
    let mut row = chat.row(None);
    for state in [
        TaskState::Asking,
        TaskState::Running,
        TaskState::Preparing,
        TaskState::Failed,
        TaskState::Done,
    ] {
        row.state = state;
        assert!(!r.expired(now, 1, std::slice::from_ref(&row)));
    }
    row.state = TaskState::Idle;
    assert!(r.expired(now, 1, &[row]));
    r.pinned = true;
    assert!(!r.expired(now, 1, &[]));
    r.pinned = false;
    r.unread = true;
    assert!(!r.expired(now, 1, &[]));
    r.unread = false;
    r.updated = 0;
    assert!(!r.expired(now, 1, &[]));
    r.last_active = 1;
    assert!(r.expired(now, 1, &[]));
    drop(chat);
    app.new_agent_session();
    saved::edit(r.backend, "x", |r| r.updated = 1);
    let mut hub = app.link.shared.agents.borrow_mut();
    hub.archive_idle(1, now);
    assert!(hub.parked.is_empty());
    assert!(saved::Saved::load().sessions[0].archived);
    saved::use_file_for_test(None);
}

#[test]
fn opening_or_clearing_a_flag_restarts_the_full_idle_period() {
    use crate::app::agent::chat::records::{SessionCommand, SessionTarget};
    use crate::app::input::context_menu::MenuCommand;
    use SessionCommand::{Archive, Open, Pin, Unread};

    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut app = opened(dir.path());
    app.sync_agent_folder();
    let backend = app.agent.chat.get().backend;
    for id in ["old", "new"] {
        app.agent.chat.get_mut().session = Some(id.into());
        saved::remember(&app.agent.chat.get(), None);
    }
    app.new_agent_session();
    let target = SessionTarget {
        backend,
        session: "old".into(),
    };
    for command in [Archive(false), Pin(false), Unread(false), Open] {
        saved::edit(backend, "old", |r| {
            r.updated = 1;
            r.last_active = 0;
            r.archived = matches!(command, Archive(false) | Open);
            r.pinned = matches!(command, Pin(false));
            r.unread = matches!(command, Unread(false));
        });
        app.refresh_agent_records();
        let before = saved::now();
        app.run_agent_session_menu(MenuCommand::AgentSession(command), target.clone());
        let saved = saved::Saved::load();
        let r = &saved.sessions[1];
        assert_eq!(r.session, "old");
        assert_eq!(r.updated, 1);
        assert!(r.last_active >= before, "{command:?}");
        let end = r.last_active + 7 * 86400;
        assert!(!r.expired(end, 7, &[]), "{command:?}");
        assert!(r.expired(end + 1, 7, &[]), "{command:?}");
    }
    saved::use_file_for_test(None);
}

#[test]
fn live_archive_checks_owner_and_activity_then_opens_as_read() {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut w = Winc::new(None, None);
    let key = w.add_detached(opened(dir.path()));
    let app = w.app(key);
    app.sync_agent_folder();
    let mut chat = app.agent.chat.get_mut();
    chat.session = Some("x".into());
    chat.push_for_test(EntryKind::User, "hello");
    saved::remember(&chat, None);
    let row = chat.row(Some(key.into()));
    drop(chat);
    let other = w.add_detached(opened(dir.path()));
    assert!(!w.app(other).can_archive(&row));
    let app = w.app(key);
    for state in [TaskState::Running, TaskState::Asking, TaskState::Preparing] {
        app.archive_task(&TaskRow {
            state,
            ..row.clone()
        });
        assert_eq!(app.agent.chat.get().id, row.id);
    }
    app.archive_task(&row);
    assert_ne!(app.agent.chat.get().id, row.id);
    assert_eq!(app.agent.chat.get().restore, Restore::Nothing);
    assert!(app.agent.chat.get().entries.is_empty());
    saved::edit(row.backend, "x", |r| r.unread = true);
    app.agent.tasks.search.set_text("hello");
    app.session_search_changed();
    let lines = app.agent_session_lines();
    assert!(matches!(lines.as_slice(), [Line::Archived(1, true)]));
    app.open_agent_line(&lines[0]);
    let lines = app.agent_session_lines();
    assert!(matches!(
        lines.as_slice(),
        [
            Line::Back(_),
            Line::Project { count: 1, .. },
            Line::Saved(_)
        ]
    ));
    app.open_agent_line(&lines[2]);
    let r = &saved::Saved::load().sessions[0];
    assert!(!r.archived && !r.unread);
    app.refresh_agent_records();
    let empty = |app: &App| {
        let lines = app.agent_session_lines();
        let [Line::Back(_), Line::Empty(note)] = lines.as_slice() else {
            panic!("{lines:?}")
        };
        *note
    };
    assert_eq!(empty(app), winc_i18n::t!("agent-chat-no-matching-sessions"));
    app.agent.tasks.search.set_text("");
    assert_eq!(empty(app), winc_i18n::t!("agent-sessions-archive-empty"));
    saved::use_file_for_test(None);
}

#[test]
fn parked_session_can_be_marked_read_reopened_and_archived() {
    use crate::app::{agent::tasks::TaskCommand, input::context_menu::MenuCommand};
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut w = Winc::new(None, None);
    let key = w.add_detached(opened(dir.path()));
    let app = w.app(key);
    app.sync_agent_folder();
    let mut chat = app.agent.chat.get_mut();
    chat.session = Some("x".into());
    chat.push_for_test(EntryKind::User, "hello");
    saved::remember(&chat, None);
    let id = chat.id;
    drop(chat);
    app.new_agent_session();
    w.settle_for_test();
    let run = |w: &mut Winc, cmd| {
        let app = w.app(key);
        app.refresh_agent_records();
        app.run_agent_task_menu(MenuCommand::AgentTask(cmd), id);
        w.settle_for_test();
    };
    for on in [true, false, true] {
        run(&mut w, TaskCommand::Unread(on));
        assert_eq!(saved::Saved::load().sessions[0].unread, on);
    }
    run(&mut w, TaskCommand::Open);
    assert!(!saved::Saved::load().sessions[0].unread);
    w.app(key).new_agent_session();
    w.settle_for_test();
    run(&mut w, TaskCommand::Archive);
    assert!(saved::Saved::load().sessions[0].archived);
    assert!(
        w.app(key)
            .link
            .shared
            .agents
            .borrow()
            .parked
            .iter()
            .all(|s| s.id != id)
    );
    saved::use_file_for_test(None);
}

#[test]
fn archiving_asks_first_only_when_it_ends_background_tasks() {
    use alula_agent::chat::{Background, BackgroundKind, Event};
    use winc_i18n::t;
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    for background in [false, true] {
        let mut w = Winc::new(None, None);
        let key = w.add_detached(opened(dir.path()));
        let app = w.app(key);
        app.sync_agent_folder();
        let mut chat = app.agent.chat.get_mut();
        chat.session = Some("x".into());
        chat.push_for_test(EntryKind::User, "hello");
        saved::remember(&chat, None);
        saved::edit(chat.backend, "x", |r| r.archived = false);
        if background {
            chat.apply(Event::Background(Background::Started {
                id: "dev".into(),
                kind: BackgroundKind::Command,
                title: "开发服务器".into(),
                command: "npm run dev".into(),
                ran: std::time::Duration::ZERO,
            }));
        }
        let row = chat.row(Some(key.into()));
        drop(chat);
        w.settle_for_test();
        let app = w.app(key);
        let archived = || saved::Saved::load().sessions[0].archived;
        app.ask_archive_task(&row);
        assert_eq!(app.overlays.alert.is_some(), background);
        if background {
            assert!(!archived());
            app.press_alert_for_test(t!("common-cancel"));
            assert!(!archived() && app.agent.chat.get().background_running());
            app.ask_archive_task(&row);
            app.press_alert_for_test(t!("agent-session-archive"));
        }
        assert!(archived());
        assert_ne!(app.agent.chat.get().id, row.id);
    }
    saved::use_file_for_test(None);
}
