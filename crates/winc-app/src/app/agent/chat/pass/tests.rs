//! 从会话列表换 Agent：原会话不变、权限不放宽、忙着的不提供、离开后迟到的结果不生效。

use crate::app::agent::chat::saved::{self, Saved};
use crate::app::agent::chat::summary::Written;
use crate::app::agent::chat::{EntryKind, Record};
use alula_agent::carry::Item;
use alula_agent::chat::{Access, Backend};
use std::sync::Arc;
use winc_i18n::t;

use super::super::handoff::carry_tests::Homes;
use super::super::records::{SessionCommand, SessionTarget};
use super::super::saved::use_file_for_test;
use super::*;
use crate::app::App;
use crate::app::agent::hub::tests::opened;
use crate::app::agent::tasks::{TaskCommand, TaskInfo, TaskRow, TaskState};
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};
use crate::app::snapshot::shoot_if_asked;
use crate::winc::{Winc, WindowKey};
use alula_agent::chat::{Decision, Event, Settings};

fn target(backend: Backend) -> SessionTarget {
    SessionTarget {
        backend,
        session: "old".into(),
    }
}

/// 记录里有一段收藏、未读、归档了的旧会话 `backend`，它上次用的模式是 `mode`；窗口里是新会话。
fn setup(backend: Backend, mode: Option<&str>) -> (tempfile::TempDir, Winc, WindowKey) {
    let dir = tempfile::tempdir().unwrap();
    use_file_for_test(Some(dir.path().join("chat.json")));
    let mut winc = Winc::new(None, None);
    let key = winc.add_detached(opened(dir.path()));
    let app = winc.app(key);
    app.config.agent_enabled = Some(true);
    app.sync_agent_folder();
    app.load_agent_saved();
    let mut old = app.agent.chat.get().fresh();
    old.backend = backend;
    old.session = Some("old".into());
    old.dir = dir.path().to_path_buf();
    old.push_for_test(EntryKind::User, "修复登录超时");
    old.agent_mode = mode.map(str::to_owned);
    old.task = Some(TaskInfo {
        repo: dir.path().into(),
        base: "main".into(),
        branch: "agent/login".into(),
    });
    saved::remember(&old, None);
    saved::edit(backend, "old", |r| {
        r.pinned = true;
        r.unread = true;
        r.archived = true;
    });
    app.refresh_agent_records();
    (dir, winc, key)
}

fn record(session: &str) -> Record {
    let sessions = Saved::load().sessions;
    sessions.into_iter().find(|r| r.session == session).unwrap()
}

fn usual(app: &mut App, backend: Backend, mode: Option<&str>) {
    let settings = Settings {
        mode: mode.map(str::to_owned),
        ..Settings::default()
    };
    app.agent.chat.get_mut().settings.insert(backend, settings);
    app.save_agent_choices();
}

fn pick(app: &mut App, backend: Backend, pass: Pass) {
    let command = MenuCommand::AgentSession(SessionCommand::Pass(pass));
    app.run_agent_session_menu(command, target(backend));
}

fn items() -> Vec<Item> {
    vec![
        Item::User {
            text: "修复登录超时".into(),
            images: vec![],
        },
        Item::Assistant("改好了".into()),
    ]
}

/// 菜单里「换 Agent 继续」下面的各项。
fn offered(menu: &[MenuEntry]) -> Option<Vec<Pass>> {
    let label = t!("agent-chat-carry-menu");
    menu.iter().find_map(|entry| match entry {
        MenuEntry::Submenu(title, items) if title == label => Some(
            (items.iter())
                .filter_map(|item| match item {
                    MenuEntry::Item(MenuCommand::AgentSession(SessionCommand::Pass(p)), true)
                    | MenuEntry::Item(MenuCommand::AgentTask(TaskCommand::Pass(p)), true) => {
                        Some(*p)
                    }
                    _ => None,
                })
                .collect(),
        ),
        _ => None,
    })
}

#[test]
fn every_saved_session_offers_the_other_agents_and_a_file_but_never_antigravity() {
    use Backend::{Antigravity, Claude, Codex};
    for (backend, to) in [
        (Claude, vec![Codex]),
        (Codex, vec![Claude]),
        (Antigravity, vec![Claude, Codex]),
    ] {
        let (_dir, mut winc, key) = setup(backend, None);
        let app = winc.app(key);
        let mut expected: Vec<_> = (to.into_iter())
            .flat_map(|to| [Pass::Full(to), Pass::Summary(to)])
            .collect();
        expected.push(Pass::File);
        assert!(expected.iter().all(|p| !p.label().is_empty()));
        let menu = app.agent_session_context_menu(&target(backend));
        assert_eq!(offered(&menu), Some(expected));
        app.open_context_menu(MenuTarget::AgentSession(target(backend)), (110., 120.));
        shoot_if_asked(app, &format!("agent-pass-menu-{}", backend.key()));
        app.dismiss_popup();
        use_file_for_test(None);
    }
}

#[test]
fn a_session_that_is_busy_or_being_read_is_not_offered() {
    let (_dir, mut winc, key) = setup(Backend::Claude, None);
    let app = winc.app(key);
    let mut chat = app.agent.chat.get().fresh();
    chat.session = Some("live".into());
    chat.push_for_test(EntryKind::User, "问");
    let row = chat.row(None);
    let menu = |app: &App, row: &TaskRow| {
        app.link.shared.agents.borrow_mut().overview.sessions = vec![row.clone()];
        offered(&app.agent_task_menu(row.id))
    };
    assert!(menu(app, &row).is_some());
    for state in [TaskState::Running, TaskState::Asking, TaskState::Preparing] {
        let busy = TaskRow {
            state,
            ..row.clone()
        };
        assert_eq!(menu(app, &busy), None, "{state:?}");
        // 菜单开着时才开始忙的，点了也不做。
        let before = app.agent.chat.get().id;
        app.pass_task(&busy, Pass::Full(Backend::Codex));
        assert_eq!(app.agent.chat.get().id, before);
    }
    let reading = TaskRow {
        carrying: true,
        ..row.clone()
    };
    assert_eq!(menu(app, &reading), None);
    // 刚在别处打开、正忙着的，列表上那一行还是记录。
    let busy = TaskRow {
        session: Some("old".into()),
        state: TaskState::Running,
        ..row
    };
    app.link.shared.agents.borrow_mut().overview.sessions = vec![busy];
    let saved = |app: &App| offered(&app.agent_session_context_menu(&target(Backend::Claude)));
    assert_eq!(saved(app), None);
    app.link
        .shared
        .agents
        .borrow_mut()
        .overview
        .sessions
        .clear();
    assert!(saved(app).is_some());
    // 正在换的那段也不再提供，取消后又能换。
    pick(app, Backend::Claude, Pass::Summary(Backend::Codex));
    assert_eq!(saved(app), None);
    app.press_agent_chat(super::super::ChatHit::CancelSummary);
    assert!(saved(app).is_some());
    use_file_for_test(None);
}

#[test]
fn a_saved_session_is_brought_over_without_opening_or_changing_it() {
    let homes = Homes::new();
    let (dir, mut winc, key) = setup(Backend::Codex, Some("read-only"));
    let app = winc.app(key);
    usual(app, Backend::Claude, Some("bypassPermissions"));
    let original = record("old");
    pick(app, Backend::Codex, Pass::Full(Backend::Claude));
    let chat = app.agent.chat.get();
    let id = chat.id;
    assert_eq!(chat.backend, Backend::Claude);
    assert_eq!(chat.title().as_deref(), Some("修复登录超时"));
    assert_eq!(
        chat.mode().as_deref(),
        Some("default"),
        "还没读完就已经收紧"
    );
    assert!(chat.incoming.is_some() && chat.record_id().is_none());
    drop(chat);
    // 读好之前不启动、不发消息，写的字留着。
    app.warm_agent_chat();
    assert!(app.agent.chat.get().entries.is_empty());
    app.agent.view.input.set_text("接着改");
    app.send_agent_input(false);
    assert_eq!(app.agent.view.input.text(), "接着改");
    assert!(app.agent.chat.get().entries.is_empty() && app.agent.chat.get().incoming.is_some());
    let progress = app.agent.chat.get().summary_progress();
    assert_eq!(
        progress,
        Some(t!("agent-chat-carry-reading", agent = "Claude"))
    );
    app.show_agent_chat_tab();
    shoot_if_asked(app, "agent-pass-reading");

    app.agent_passed(Passed::Read(id, Ok(items())));
    assert_eq!(homes.written(), 1);
    let chat = app.agent.chat.get();
    assert_eq!((chat.id, chat.backend), (id, Backend::Claude));
    assert!(chat.incoming.is_none());
    assert_eq!(chat.task, original.task, "还在原来的工作树里");
    let new = chat.session.clone().unwrap();
    assert_ne!(new, "old");
    assert_eq!(app.agent.view.input.text(), "接着改");
    // 原来那条一点没变，平时给 Claude 选的也没变。
    assert_eq!(record("old"), original);
    let settings = Saved::load().settings;
    let claude = settings.iter().find(|(b, _)| *b == Backend::Claude);
    assert_eq!(claude.unwrap().1.mode.as_deref(), Some("bypassPermissions"));
    drop(chat);
    drop(winc);

    // 没问就重启：还用收紧后的权限。
    let mut winc = Winc::new(None, None);
    let key = winc.add_detached(opened(dir.path()));
    let app = winc.app(key);
    app.sync_agent_folder();
    app.load_agent_saved();
    app.refresh_agent_records();
    assert_eq!(
        app.agent.chat.get().mode().as_deref(),
        Some("bypassPermissions")
    );
    app.open_agent_record(&record(&new));
    assert_eq!(app.agent.chat.get().mode().as_deref(), Some("default"));
    use_file_for_test(None);
}

#[test]
fn the_stricter_of_the_last_turn_and_the_usual_choice_counts() {
    for (last, chosen, now) in [
        // 上一轮更严：平时的选择后来放宽了也不算。
        (Some("plan"), Some("full-access"), Some(Access::Plan)),
        (Some("full-access"), Some("read-only"), Some(Access::Ask)),
        (Some("auto"), None, Some(Access::Workspace)),
        (None, Some("auto"), Some(Access::Workspace)),
        (None, None, None),
    ] {
        let (_dir, mut winc, key) = setup(Backend::Codex, last);
        usual(winc.app(key), Backend::Codex, chosen);
        assert_eq!(record_access(&record("old")), now, "{last:?} {chosen:?}");
        use_file_for_test(None);
    }
    // 只属于那段会话的模式优先于平时的。
    let (_dir, mut winc, key) = setup(Backend::Codex, Some("read-only"));
    usual(winc.app(key), Backend::Codex, Some("full-access"));
    saved::edit(Backend::Codex, "old", |r| r.own_mode = true);
    assert_eq!(record_access(&record("old")), Some(Access::Ask));
    use_file_for_test(None);
}

#[test]
fn unknown_permissions_start_in_plan_mode() {
    let _homes = Homes::new();
    let (_dir, mut winc, key) = setup(Backend::Codex, None);
    let app = winc.app(key);
    usual(app, Backend::Claude, Some("bypassPermissions"));
    pick(app, Backend::Codex, Pass::Full(Backend::Claude));
    let id = app.agent.chat.get().id;
    app.agent_passed(Passed::Read(id, Ok(items())));
    assert_eq!(app.agent.chat.get().mode().as_deref(), Some("plan"));
    use_file_for_test(None);
}

#[test]
fn a_summary_arrives_in_the_new_session_and_goes_with_the_first_question() {
    let (_dir, mut winc, key) = setup(Backend::Antigravity, Some("default"));
    let app = winc.app(key);
    usual(app, Backend::Codex, Some("full-access"));
    let original = record("old");
    pick(app, Backend::Antigravity, Pass::Summary(Backend::Codex));
    let id = app.agent.chat.get().id;
    // Antigravity 拦不住写文件，摘要由要换到的 Agent 写。
    assert_eq!(
        app.agent.chat.get().summary_progress(),
        Some(t!("agent-chat-summary-running", agent = "Codex"))
    );
    app.show_agent_chat_tab();
    shoot_if_asked(app, "agent-pass-summary-running");
    let written = Written {
        by: Backend::Codex,
        text: "## 目标\n修复登录超时".into(),
    };
    app.agent_passed(Passed::Summary(id, Ok(written)));
    let chat = app.agent.chat.get();
    assert_eq!((chat.id, chat.backend), (id, Backend::Codex));
    assert_eq!(chat.mode().as_deref(), Some("read-only"));
    assert_eq!(chat.title().as_deref(), Some("修复登录超时"));
    let tool = chat.entries.last().unwrap().tool.as_deref().unwrap();
    assert!(tool.open && tool.detail.contains("修复登录超时"));
    assert_eq!(app.agent.view.attachments.len(), 1);
    assert_eq!(record("old"), original);
    drop(chat);
    app.show_agent_chat_tab();
    shoot_if_asked(app, "agent-pass-summary-ready");
    use_file_for_test(None);
}

#[test]
fn leaving_or_cancelling_drops_a_late_result() {
    let homes = Homes::new();
    for leave in [true, false] {
        let (_dir, mut winc, key) = setup(Backend::Codex, Some("read-only"));
        let app = winc.app(key);
        pick(app, Backend::Codex, Pass::Full(Backend::Claude));
        let id = app.agent.chat.get().id;
        let alive = Arc::downgrade(app.agent.chat.get().summing.as_ref().unwrap());
        if leave {
            app.new_agent_session();
            assert_ne!(app.agent.chat.get().id, id, "「＋」不能拿它当新会话");
            let hub = app.link.shared.agents.borrow();
            assert!(!hub.parked().any(|s| s.id == id), "空的不留");
        } else {
            app.press_agent_chat(super::super::ChatHit::CancelSummary);
            assert_eq!(app.agent.chat.get().entries.len(), 1);
        }
        assert_eq!(alive.strong_count(), 0, "后台要停下");
        app.agent_passed(Passed::Read(id, Ok(items())));
        assert_eq!(homes.written(), 0);
        assert!(app.agent.chat.get().session.is_none());
        use_file_for_test(None);
    }
}

#[test]
fn a_failure_is_said_in_the_new_session_and_can_be_tried_again() {
    let _homes = Homes::new();
    let (_dir, mut winc, key) = setup(Backend::Codex, Some("read-only"));
    let app = winc.app(key);
    pick(app, Backend::Codex, Pass::Full(Backend::Claude));
    let id = app.agent.chat.get().id;
    app.agent_passed(Passed::Read(id, Err("timed out".into())));
    let said = (app.agent.chat.get().entries.last().unwrap().text).clone();
    assert_eq!(said, t!("agent-chat-carry-failed", error = "timed out"));
    assert!(app.agent.chat.get().incoming.is_none());
    let menu = app.agent_session_context_menu(&target(Backend::Codex));
    assert!(offered(&menu).is_some());
    use_file_for_test(None);
}

#[test]
fn a_parked_session_keeps_running_state_and_its_own_permissions_count() {
    let _homes = Homes::new();
    let (dir, mut winc, key) = setup(Backend::Codex, None);
    let app = winc.app(key);
    usual(app, Backend::Codex, Some("full-access"));
    let mut live = app.agent.chat.get().fresh();
    live.backend = Backend::Codex;
    live.session = Some("live".into());
    live.dir = dir.path().to_path_buf();
    live.own_mode = Some(Some("plan".into()));
    live.push_for_test(EntryKind::User, "停放着的");
    let (id, row) = (live.id, live.row(None));
    app.link.shared.agents.borrow_mut().park(live);
    app.link.shared.agents.borrow_mut().overview.sessions = vec![row];
    let command = MenuCommand::AgentTask(TaskCommand::Pass(Pass::Full(Backend::Claude)));
    app.run_agent_task_menu(command, id);
    let new = app.agent.chat.get().id;
    app.agent_passed(Passed::Read(new, Ok(items())));
    assert_eq!(app.agent.chat.get().mode().as_deref(), Some("plan"));
    let hub = app.link.shared.agents.borrow();
    let parked = hub.parked().find(|s| s.id == id).unwrap();
    assert_eq!(parked.session.as_deref(), Some("live"));
    assert_eq!(parked.entries.len(), 1);
    drop(hub);
    use_file_for_test(None);
}

#[test]
fn a_saved_file_is_pointed_to_from_the_clipboard() {
    let (dir, mut winc, key) = setup(Backend::Claude, None);
    let app = winc.app(key);
    let path = dir.path().join("handoffs").join("claude-old.md");
    app.agent_passed(Passed::File(Ok(path.clone())));
    let copied = app.clipboard_text().unwrap();
    assert!(copied.contains(&path.display().to_string()), "{copied}");
    assert_eq!(app.notices.text(), Some(t!("agent-handoff-saved")));
    app.agent_passed(Passed::File(Err("没读出来".into())));
    assert!(app.notices.text().unwrap().contains("没读出来"));
    use_file_for_test(None);
}

#[test]
fn approvals_waiting_in_a_live_session_hide_the_menu() {
    let (_dir, mut winc, key) = setup(Backend::Claude, None);
    let app = winc.app(key);
    let mut chat = app.agent.chat.get().fresh();
    chat.session = Some("live".into());
    chat.push_for_test(EntryKind::User, "问");
    chat.apply(Event::Approval(alula_agent::chat::Approval {
        id: winc_config::Json::Number(1.0),
        what: alula_agent::chat::ApprovalKind::Command {
            command: "ls".into(),
            reason: None,
        },
        remember: alula_agent::chat::Remember::No,
        decisions: vec![Decision::Allow, Decision::Deny],
    }));
    let row = chat.row(None);
    app.link.shared.agents.borrow_mut().overview.sessions = vec![row.clone()];
    assert_eq!(offered(&app.agent_task_menu(row.id)), None);
    use_file_for_test(None);
}
