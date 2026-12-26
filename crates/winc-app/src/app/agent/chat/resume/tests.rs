use crate::app::agent::chat::EntryKind;
use crate::app::agent::chat::saved::now;
use alula_agent::chat::Event;
use alula_agent::chat::RateLimit;
use alula_host::chat::resume::MARGIN;
use std::time::Instant;
use winc_i18n::t;

fn rejected(resets: u64) -> Event {
    Event::RateLimit(RateLimit {
        window: "five_hour".into(),
        used: Some(1.0),
        resets: Some(resets),
        rejected: true,
    })
}

#[test]
fn a_used_up_limit_can_be_set_to_continue_after_the_reset() {
    let mut app = crate::app::snapshot::blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    app.agent.chat.get_mut().push(EntryKind::User, "改一下");
    app.agent.chat.get_mut().flow.begin_turn();
    let resets = now() + 3 * 3600;
    app.agent_chat_event(rejected(resets));
    app.agent_chat_event(Event::TurnDone {
        status: "failed".into(),
        error: Some("You've hit your limit".into()),
    });
    let chat = app.agent.chat.get();
    assert!(chat.limit_hit().is_some());
    assert_eq!(chat.auto_resume_at(), None);
    drop(chat);
    crate::app::snapshot::shoot_if_asked(&mut app, "agent-limit-reached");
    let hit = super::super::ChatHit::AutoResume;
    assert!(app.agent.view.hits.iter().any(|(_, h)| *h == hit));

    app.toggle_agent_auto_resume();
    assert_eq!(app.agent.chat.get().auto_resume_at(), Some(resets + MARGIN));
    crate::app::snapshot::shoot_if_asked(&mut app, "agent-limit-armed");
    // 没到点：等着，不发。
    let later = app.agent.chat.get_mut().auto_resume_tick(Instant::now());
    assert!(matches!(later, Some(Some(_))));

    // 到点了：没有连着 Agent 时「继续」排在队首，连上就发。
    app.agent.chat.get_mut().flow.continue_at = Some(now() - 1);
    assert_eq!(
        app.agent.chat.get_mut().auto_resume_tick(Instant::now()),
        Some(None)
    );
    assert_eq!(
        app.agent.chat.get().flow.waiting_for_test()[0],
        t!("agent-limit-continue-prompt")
    );
    assert!(app.agent.chat.get().limit_hit().is_none());

    // 再勾一次就去掉。
    app.agent_chat_event(rejected(resets));
    app.agent.chat.get_mut().toggle_auto_resume();
    app.agent.chat.get_mut().toggle_auto_resume();
    assert_eq!(app.agent.chat.get().auto_resume_at(), None);
}

#[test]
fn a_turn_that_completes_forgets_the_limit() {
    let mut app = crate::app::snapshot::blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.agent_chat_event(rejected(now() + 60));
    app.agent.chat.get_mut().toggle_auto_resume();
    app.agent_chat_event(Event::TurnDone {
        status: "completed".into(),
        error: None,
    });
    assert!(app.agent.chat.get().limit_hit().is_none());
    assert_eq!(app.agent.chat.get().auto_resume_at(), None);
}
