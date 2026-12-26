//! 删除会话：三家各自的确认、失败时列表不变、正在用的不能删。全用临时目录和假数据。

use crate::app::App;
use crate::app::agent::chat::handoff::MoreAction;
use crate::app::agent::chat::records::{SessionCommand, SessionTarget};
use crate::app::agent::chat::saved;
use crate::app::agent::chat::{EntryKind, saved::Saved};
use crate::app::agent::hub::tests::opened;
use crate::app::agent::tasks::{Line, TaskInfo};
use crate::app::input::context_menu::MenuCommand;
use crate::app::snapshot::shoot_if_asked;
use crate::winc::{Winc, WindowKey};
use alula_agent::chat::Backend;
use alula_agent::chat::Event;
use winc_i18n::t;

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

/// 从「⋯」菜单里点删除。
fn pick(app: &mut App) {
    assert!(
        app.agent
            .chat
            .get()
            .more_actions()
            .contains(&MoreAction::Delete)
    );
    app.run_more(MoreAction::Delete);
}

fn ids() -> Vec<String> {
    let sessions = Saved::load().sessions;
    sessions.into_iter().map(|r| r.session).collect()
}

fn notice(app: &App) -> String {
    app.notices.text().unwrap_or_default().to_owned()
}

#[test]
fn agents_without_deletion_only_leave_the_list_and_say_so() {
    for backend in [Backend::Claude, Backend::Antigravity] {
        let (dir, mut winc, key) = setup(backend);
        let app = winc.app(key);
        app.agent.chat.get_mut().task = Some(TaskInfo {
            repo: dir.path().into(),
            base: "main".into(),
            branch: "agent/login".into(),
        });
        app.agent.view.input.set_text("还没发");
        pick(app);
        let alert = app.overlays.alert.as_ref().unwrap();
        let titles: Vec<_> = alert.buttons.iter().map(|b| b.title.as_str()).collect();
        assert_eq!(
            titles,
            [t!("agent-session-menu-remove"), t!("common-cancel")]
        );
        assert!(alert.message.contains("修复登录超时"));
        assert!(alert.detail.contains(backend.name()));
        assert!(alert.detail.contains(t!("agent-sessions-cli")));
        assert!(alert.detail.contains(t!("agent-session-delete-tree")));
        shoot_if_asked(app, &format!("agent-delete-{}", backend.key()));
        app.press_alert_for_test(t!("common-cancel"));
        assert_eq!(ids(), ["one"]);
        assert_eq!(app.agent.chat.get().session.as_deref(), Some("one"));

        pick(app);
        app.press_alert_for_test(t!("agent-session-menu-remove"));
        assert!(ids().is_empty());
        assert!(
            app.agent.chat.get().record_id().is_none() && app.agent.chat.get().entries.is_empty()
        );
        assert_eq!(app.agent.view.input.text(), "还没发");
        assert!(dir.path().exists());
        assert!(app.link.shared.agents.borrow().deleting.is_empty());
        saved::use_file_for_test(None);
    }
}

#[test]
fn deleting_warns_that_background_tasks_end() {
    use alula_agent::chat::{Background, BackgroundKind};
    let (_dir, mut winc, key) = setup(Backend::Claude);
    let app = winc.app(key);
    let warning = t!("agent-session-delete-background");
    let warned = |app: &App| (app.overlays.alert.as_ref().unwrap().detail).starts_with(warning);
    pick(app);
    assert!(!warned(app));
    app.press_alert_for_test(t!("common-cancel"));
    app.agent
        .chat
        .get_mut()
        .apply(Event::Background(Background::Started {
            id: "dev".into(),
            kind: BackgroundKind::Command,
            title: "开发服务器".into(),
            command: "npm run dev".into(),
            ran: std::time::Duration::ZERO,
        }));
    pick(app);
    assert!(warned(app));
    saved::use_file_for_test(None);
}

#[test]
fn deleting_forever_takes_a_deliberate_choice() {
    use winit::keyboard::{Key, NamedKey};
    let forever = t!("agent-session-delete-forever");
    let deleting = |app: &App| !app.link.shared.agents.borrow().deleting.is_empty();

    // 刚打开就按回车、空格或 Esc：都是取消。
    let (_dir, mut winc, key) = setup(Backend::Codex);
    let app = winc.app(key);
    for pressed in [NamedKey::Enter, NamedKey::Space, NamedKey::Escape] {
        pick(app);
        let alert = app.overlays.alert.as_ref().unwrap();
        // 系统提示框按 ↩ 触发没有快捷键的第一个按钮：这里第一个绑着 Esc。
        assert!(!alert.buttons[0].destructive && alert.buttons[0].key.is_some());
        let delete = alert.buttons.iter().find(|b| b.title == forever).unwrap();
        assert!(delete.destructive && delete.key.is_none());
        assert!(app.alert_key(&Key::Named(pressed), false));
        assert!(app.overlays.alert.is_none());
        assert_eq!(ids(), ["one"]);
        assert_eq!(app.agent.chat.get().session.as_deref(), Some("one"));
        assert!(!deleting(app));
    }
    saved::use_file_for_test(None);

    // 每个按钮各做各的：（记录还在、正在永久删除）。
    for (title, kept, forever) in [
        (t!("common-cancel"), true, false),
        (t!("agent-session-menu-remove"), false, false),
        (forever, true, true),
    ] {
        let (_dir, mut winc, key) = setup(Backend::Codex);
        let app = winc.app(key);
        pick(app);
        app.press_alert_for_test(title);
        assert_eq!(!ids().is_empty(), kept, "{title}");
        assert_eq!(deleting(app), forever, "{title}");
        saved::use_file_for_test(None);
    }

    // 自己移过去再按回车可以永久删除。
    let (_dir, mut winc, key) = setup(Backend::Codex);
    let app = winc.app(key);
    pick(app);
    for _ in 0..2 {
        app.alert_key(&Key::Named(NamedKey::ArrowLeft), false);
    }
    app.alert_key(&Key::Named(NamedKey::Enter), false);
    assert!(deleting(app));
    saved::use_file_for_test(None);
}

#[test]
fn codex_keeps_the_row_until_the_deletion_succeeds() {
    let (_dir, mut winc, key) = setup(Backend::Codex);
    let app = winc.app(key);
    saved::edit(Backend::Codex, "one", |r| r.set_pinned(true));
    let target = SessionTarget {
        backend: Backend::Codex,
        session: "one".into(),
    };
    let line = |app: &mut App| {
        app.refresh_agent_records();
        let lines = app.agent_session_lines();
        lines.into_iter().find_map(|l| match l {
            Line::Saved(s) => Some(s),
            _ => None,
        })
    };
    pick(app);
    shoot_if_asked(app, "agent-delete-codex");
    app.press_alert_for_test(t!("agent-session-delete-forever"));
    winc.settle_for_test();
    // 删完以前还列着，但点不开、没有菜单，也不会自动续上。
    let app = winc.app(key);
    let row = line(app).unwrap();
    assert_eq!(row.detail_label(), Some(t!("agent-session-deleting")));
    app.open_saved_session(&row.record);
    assert!(app.agent.chat.get().record_id().is_none());
    assert!(app.agent_session_context_menu(&target).is_empty());
    app.agent.chat.get_mut().backend = Backend::Codex;
    assert!(app.latest_agent_record().is_none());

    // 失败：说明原因，记录原样，还能再删。
    winc.agent_session_deleted(Backend::Codex, "one", Err("no rollout".into()));
    let app = winc.app(key);
    assert!(notice(app).contains("no rollout"));
    let row = line(app).unwrap();
    assert!(!row.deleting && row.record.pinned);
    let delete = MenuCommand::AgentSession(SessionCommand::Delete);
    app.run_agent_session_menu(delete, target);
    app.press_alert_for_test(t!("agent-session-delete-forever"));
    winc.agent_session_deleted(Backend::Codex, "one", Ok(()));
    assert!(ids().is_empty());
    assert!(line(winc.app(key)).is_none());
    saved::use_file_for_test(None);
}

#[test]
fn a_session_in_use_cannot_be_deleted_even_after_the_question() {
    let (_dir, mut winc, key) = setup(Backend::Claude);
    let app = winc.app(key);
    pick(app);
    // 确认框开着时又开始回答了。
    app.agent.chat.get_mut().apply(Event::TurnStarted);
    app.press_alert_for_test(t!("agent-session-menu-remove"));
    assert_eq!(ids(), ["one"]);
    assert_eq!(app.agent.chat.get().session.as_deref(), Some("one"));
    assert_eq!(notice(app), t!("agent-session-delete-busy"));
    let items = app.agent.chat.get().more_items();
    let item = (items.iter()).find(|i| i.label == t!("agent-session-delete"));
    assert!(item.unwrap().disabled);
    pick(app);
    assert!(app.overlays.alert.is_none());

    // 停放后闲着的可以从会话列表里删。
    app.agent.chat.get_mut().apply(Event::TurnDone {
        status: "completed".into(),
        error: None,
    });
    let id = app.agent.chat.get().id;
    app.new_agent_session();
    winc.settle_for_test();
    let app = winc.app(key);
    app.run_agent_task_menu(
        MenuCommand::AgentTask(crate::app::agent::tasks::TaskCommand::Delete),
        id,
    );
    app.press_alert_for_test(t!("agent-session-menu-remove"));
    winc.settle_for_test();
    assert!(ids().is_empty());
    assert!(winc.app(key).agent_task_by_id(id).is_none());
    saved::use_file_for_test(None);
}
