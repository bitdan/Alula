use super::*;
use crate::app::agent::chat::ChatHit;
use crate::app::snapshot::{blank_app, shoot_if_asked};
use alula_agent::chat::Backend;

fn opened() -> App {
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    {
        let mut chat = app.agent.chat.get_mut();
        chat.backend = Backend::Claude;
        chat.push(EntryKind::User, "earlier turn");
        chat.push(EntryKind::User, "original question");
        chat.push(EntryKind::Agent, "first part");
        chat.push(EntryKind::Agent, "second part");
        chat.push(EntryKind::User, "main task");
        chat.flow.begin_turn();
    }
    app.agent.view.input.set_text("draft");
    app.press_agent_chat(ChatHit::Aside(3));
    app
}

#[test]
fn a_follow_up_only_quotes_one_turn_and_keeps_the_running_chat() {
    let mut app = opened();
    let main = app.agent.chat.get().id;
    let panel = app.overlays.aside.as_mut().unwrap();
    assert_eq!(panel.source, "original question");
    assert_eq!(panel.quote, "first part\n\nsecond part");
    panel.pending = Some("why?".into());
    let panel = Arc::downgrade(&panel.lifetime);
    app.agent
        .chat
        .get_mut()
        .push(EntryKind::Agent, "still running");
    app.receive_aside(Reply {
        panel,
        result: Ok("because".into()),
    });
    let prompt = app.overlays.aside.as_ref().unwrap().prompt("more?");
    for included in [
        "original question",
        "first part",
        "second part",
        "why?",
        "because",
        "more?",
    ] {
        assert!(prompt.contains(included));
    }
    for excluded in ["earlier turn", "main task", "still running", "draft"] {
        assert!(!prompt.contains(excluded));
    }
    shoot_if_asked(&mut app, "agent-aside");
    app.press_aside(Hit::Close);
    assert_eq!(app.agent.chat.get().id, main);
    assert_eq!(app.agent.chat.get().entries.len(), 6);
    assert_eq!(app.agent.view.input.text(), "draft");
}

#[test]
fn closing_cancels_and_late_replies_cannot_replace_another_question() {
    let mut app = opened();
    let old = Arc::downgrade(&app.overlays.aside.as_ref().unwrap().lifetime);
    app.press_aside(Hit::Close);
    assert!(old.upgrade().is_none());
    app.open_aside(3);
    let panel = app.overlays.aside.as_mut().unwrap();
    panel.pending = Some("new".into());
    let current = Arc::downgrade(&panel.lifetime);
    app.receive_aside(Reply {
        panel: old,
        result: Ok("late".into()),
    });
    app.receive_aside(Reply {
        panel: current,
        result: Err(AskError::NotReadOnly),
    });
    let panel = app.overlays.aside.as_ref().unwrap();
    assert_eq!(panel.input.text(), "new");
    assert!(panel.error.is_some() && panel.turns.is_empty());
}
