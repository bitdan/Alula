use alula_agent::chat::{Backend, Event, Input, Past};

use super::*;
use crate::app::App;
use crate::app::agent::chat::records::SessionCommand;
use crate::app::agent::chat::saved;
use crate::app::agent::hub::tests::opened;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};
use crate::app::snapshot::shoot_if_asked;

/// 续上的 Codex 会话：两轮有编号，第一轮途中追加过一句；最早的一轮没有编号。
fn setup() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut app = opened(dir.path());
    app.sync_agent_folder();
    app.load_agent_saved();
    let chat = &mut app.agent.chat;
    chat.backend = Backend::Codex;
    for event in [
        Event::Ready {
            model: "gpt".into(),
        },
        Event::CanRevert,
        Event::Session("one".into()),
        Event::History(vec![
            Past::User("很早的".into()),
            Past::Assistant("嗯".into()),
            Past::Turn("a".into()),
            Past::User("改登录".into()),
            Past::User("顺便加日志".into()),
            Past::Assistant("改好了".into()),
            Past::Turn("b".into()),
            Past::User("再改注册".into()),
            Past::Assistant("也好了".into()),
        ]),
    ] {
        chat.apply(event);
    }
    (dir, app)
}

fn at(app: &App, text: &str) -> usize {
    let entries = &app.agent.chat.entries;
    entries.iter().position(|e| e.text == text).unwrap()
}

/// 菜单里的重来两项和各自能不能点。
fn offered(app: &App, text: &str) -> Vec<(SessionCommand, bool)> {
    (app.agent_chat_menu(Some(at(app, text))).into_iter())
        .filter_map(|item| match item {
            MenuEntry::Item(MenuCommand::AgentSession(c), on) => Some((c, on)),
            _ => None,
        })
        .collect()
}

#[test]
fn only_questions_that_started_a_turn_offer_to_go_back() {
    use SessionCommand::{ForkHere, Revert};
    let (_dir, mut app) = setup();
    app.show_agent_chat_tab();
    app.terminal.width = 480.0;
    app.relayout();
    shoot_if_asked(&mut app, "agent-rewind");
    // 用鼠标点得到。
    let area = app.agent.view.transcript;
    let entry = at(&app, "改登录");
    let row = (app.agent.view.runs.iter())
        .find(|run| run.entry == entry)
        .unwrap()
        .rect;
    let point = (row.x + 4.0, row.y + row.h / 2.0);
    assert!(area.contains(point.0, point.1));
    let target = app.agent_chat_context_target(point.0, point.1).unwrap();
    assert_eq!(target, MenuTarget::AgentChat(Some(entry)));
    app.open_context_menu(target, point);
    shoot_if_asked(&mut app, "agent-rewind-menu");
    // Agent 没开着：能分叉，不能回退。
    assert_eq!(offered(&app, "改登录"), [(ForkHere, true), (Revert, false)]);
    for text in ["很早的", "顺便加日志", "改好了"] {
        assert!(offered(&app, text).is_empty(), "{text}");
    }
    // 旧格式的会话不能回退。
    app.agent.chat.apply(Event::Ready {
        model: "gpt".into(),
    });
    assert_eq!(offered(&app, "再改注册"), [(ForkHere, true)]);
    app.agent.chat.flow.in_turn = true;
    assert_eq!(offered(&app, "再改注册"), [(ForkHere, false)]);
    app.agent.chat.flow.in_turn = false;
    // 别的 Agent 没有编号，有也不给。
    app.agent.chat.backend = Backend::Claude;
    assert!(offered(&app, "改登录").is_empty());
    saved::use_file_for_test(None);
}

#[test]
fn a_sent_question_gets_the_id_of_its_turn() {
    let mut chat = Session {
        backend: Backend::Codex,
        session: Some("one".into()),
        ..Session::default()
    };
    chat.queue_for_test("第一问");
    chat.flow.deliver();
    assert!(chat.send_next(|_, _, _| true));
    // 编号回来以前又追加了一句。
    chat.push(EntryKind::User, "追加");
    chat.apply(Event::TurnId("a".into()));
    let turns: Vec<_> = chat.entries.iter().map(|e| e.turn.as_deref()).collect();
    assert_eq!(turns, [Some("a"), None]);
    // 不是提问开始的一轮没有地方记。
    chat.apply(Event::TurnId("b".into()));
    assert_eq!(chat.turn_entry("b"), None);
}

#[test]
fn forking_at_a_question_leaves_the_original_and_puts_the_question_back() {
    let (_dir, mut app) = setup();
    app.agent.view.input.set_text("原来的草稿");
    let source = app.agent.chat.id;
    let entry = at(&app, "再改注册");
    app.run_agent_chat_menu(
        MenuCommand::AgentSession(SessionCommand::ForkHere),
        Some(entry),
    );
    let chat = &app.agent.chat;
    assert_ne!(chat.id, source);
    assert_eq!(chat.pending_fork(), Some("one"));
    assert_eq!(chat.flow.fork_before.as_deref(), Some("b"));
    assert!(chat.entries.is_empty());
    assert_eq!(app.agent.view.input.text(), "再改注册");
    {
        let hub = app.link.shared.agents.borrow();
        let old = hub.parked().find(|s| s.id == source).unwrap();
        assert_eq!(old.draft.as_ref().unwrap().0.text(), "原来的草稿");
        assert!(old.entries.iter().any(|e| e.text == "也好了"));
    }
    // 失败了重试，仍然只到那条提问之前。
    app.agent_chat_event(Event::OpenFailed("turn not found".into()));
    assert_eq!(app.agent.chat.pending_fork(), Some("one"));
    assert_eq!(app.agent.chat.flow.fork_before.as_deref(), Some("b"));
    assert_eq!(app.agent.view.input.text(), "再改注册");
    saved::use_file_for_test(None);
}

#[test]
fn reverting_asks_first_and_says_files_stay() {
    use winit::keyboard::{Key, NamedKey};
    let (_dir, mut app) = setup();
    let before = app.agent.chat.rewind_at(at(&app, "改登录")).unwrap();
    for pressed in [NamedKey::Enter, NamedKey::Space, NamedKey::Escape] {
        app.ask_revert(before.clone());
        let alert = app.overlays.alert.as_ref().unwrap();
        assert!(alert.message.contains("改登录"));
        assert_eq!(alert.detail, t!("agent-chat-revert-detail", count = 3));
        assert!(!alert.buttons[0].destructive && alert.buttons[1].destructive);
        shoot_if_asked(&mut app, "agent-revert");
        assert!(app.alert_key(&Key::Named(pressed), false));
        assert!(app.overlays.alert.is_none());
    }
    let count = app.agent.chat.entries.len();
    // 确认期间 Agent 停了：什么都不做，说一声。
    let id = app.agent.chat.id;
    app.revert_agent_chat(id, "a");
    assert_eq!(app.agent.chat.entries.len(), count);
    assert_eq!(
        app.status.message.as_deref(),
        Some(t!("agent-chat-rewind-busy"))
    );
    saved::use_file_for_test(None);
}

#[test]
fn a_finished_revert_drops_the_later_talk_only() {
    let (_dir, mut app) = setup();
    app.agent.view.input.set_text("草稿");
    app.agent_chat_event(Event::Reverted("b".into()));
    let chat = &app.agent.chat;
    assert!(chat.entries.iter().any(|e| e.text == "改好了"));
    assert!(!chat.entries.iter().any(|e| e.text == "再改注册"));
    let last = chat.entries.last().unwrap();
    assert_eq!(last.text, t!("agent-chat-reverted"));
    assert_eq!(chat.restart_id(), Some("one"), "还是同一段会话");
    assert_eq!(app.agent.view.input.text(), "再改注册\n\n草稿");
    assert!(app.agent.view.attachments.is_empty());

    // 没成：对话和输入框都不变。
    let entries = app.agent.chat.entries.clone();
    app.agent_chat_event(Event::RevertFailed("no".into()));
    assert_eq!(app.agent.chat.entries, entries);
    assert!(app.notices.text().unwrap().contains("no"));

    // 停放着时提问留在草稿里。
    app.agent.chat.put_back("改登录");
    assert_eq!(app.agent.chat.draft.as_ref().unwrap().0.text(), "改登录");
    // 退到最早有编号的一轮之前，更早的还在。
    app.agent_chat_event(Event::Reverted("a".into()));
    assert_eq!(app.agent.chat.entries[0].text, "很早的");
    // 能接着问。
    app.agent.chat.queue_for_test("接着");
    app.agent.chat.flow.deliver();
    assert!(app.agent.chat.send_next(|_, input, _| {
        assert_eq!(input, [Input::Text("接着".into())]);
        true
    }));
    saved::use_file_for_test(None);
}
