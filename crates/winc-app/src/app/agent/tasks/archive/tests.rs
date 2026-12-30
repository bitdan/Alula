use crate::app::agent::chat::Restore;
use crate::app::agent::chat::Session;
use crate::app::agent::chat::saved;
use crate::app::agent::tasks::{TaskRow, TaskState};
use crate::app::agent::{chat::EntryKind, hub::tests::opened, tasks::Line};
use crate::winc::Winc;

#[test]
fn archive_spans_folded_projects_and_restores_into_the_original_group() {
    use crate::app::agent::chat::records::{SessionCommand, SessionTarget};
    use crate::app::input::context_menu::MenuCommand;

    let root = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(root.path().join("chat.json")));
    let alpha = root.path().join("alpha");
    let beta = root.path().join("beta");
    std::fs::create_dir(&alpha).unwrap();
    std::fs::create_dir(&beta).unwrap();
    let mut app = opened(&alpha);
    app.sync_agent_folder();
    let backend = app.agent.chat.get().backend;
    for (dir, id, updated) in [
        (&alpha, "one", 2),
        (&beta, "two", 1),
        (&alpha, "three", 0),
        (&beta, "four", 0),
    ] {
        let mut chat = Session {
            backend,
            dir: dir.clone(),
            session: Some(id.into()),
            ..Session::default()
        };
        chat.push_for_test(EntryKind::User, id);
        saved::remember(&chat, None);
        saved::edit(backend, id, |r| {
            r.archived = updated > 0;
            r.updated = updated;
        });
    }
    saved::edit(backend, "four", |r| r.archived = true);
    app.refresh_agent_records();
    assert!(app.agent_session_lines().iter().any(|line|
        matches!(line, Line::Project {name, archived_only:true, count:0, ..} if name == "beta")));
    saved::edit(backend, "four", |r| r.archived = false);
    app.refresh_agent_records();
    for line in app.agent_session_lines() {
        if matches!(
            line,
            Line::Project { open: true, .. } | Line::Archived(2, false)
        ) {
            app.open_agent_line(&line);
        }
    }
    let lines = app.agent_session_lines();
    assert!(
        matches!(lines.as_slice(), [.., Line::Project {open:false,count:1,..}, Line::Project {open:false,count:1,..}, Line::Archived(2,false),Line::Saved(a),Line::Saved(b)]
        if a.project.as_deref()==Some("alpha") && b.project.as_deref()==Some("beta"))
    );
    app.agent.tasks.search.set_text("beta");
    app.session_search_changed();
    assert!(
        matches!(app.agent_session_lines().as_slice(), [.., Line::Archived(1,true), Line::Saved(s)] if s.record.session=="two")
    );
    app.agent.tasks.search.set_text("");
    app.run_agent_session_menu(
        MenuCommand::AgentSession(SessionCommand::Archive(false)),
        SessionTarget {
            backend,
            session: "two".into(),
        },
    );
    app.refresh_agent_records();
    let lines = app.agent_session_lines();
    let beta = lines
        .iter()
        .find(|l| matches!(l,Line::Project{name,count:2,open:false,..} if name=="beta"))
        .unwrap();
    app.open_agent_line(beta);
    assert!(
        matches!(app.agent_session_lines().as_slice(), [.., Line::Project{name,open:true,..}, Line::Saved(a), Line::Saved(b),Line::Archived(1,false),Line::Saved(c)]
        if name=="beta" && [a.record.session.as_str(),b.record.session.as_str()].contains(&"two") && c.record.session=="one")
    );
    saved::use_file_for_test(None);
}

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
        [Line::Archived(1, true), Line::Saved(s)] if s.project.is_some()
    ));
    app.open_agent_line(&lines[1]);
    let r = &saved::Saved::load().sessions[0];
    assert!(!r.archived && !r.unread);
    app.refresh_agent_records();
    app.agent.tasks.search.set_text("");
    assert!(
        !app.agent_session_lines()
            .iter()
            .any(|l| matches!(l, Line::Archived(..)))
    );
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
