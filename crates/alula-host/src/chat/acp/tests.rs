use super::*;

use alula_agent::chat::{Approval, ApprovalKind, Backend, Decision, Event, Remember};
use winc_config::Json;

#[test]
fn cancel_clears_the_card_without_marking_the_turn_as_failed() {
    let mut chat = Session {
        backend: Backend::Antigravity,
        ..Session::default()
    };
    chat.apply(Event::TurnStarted);
    chat.apply(Event::Approval(Approval {
        id: Json::Number(1.0),
        what: ApprovalKind::Tool {
            name: "edit".into(),
            detail: String::new(),
        },
        remember: Remember::No,
        decisions: vec![Decision::Deny],
    }));
    chat.clear_turn_requests();
    assert!(chat.approvals.is_empty());
    chat.apply(Event::TurnDone {
        status: "interrupted".into(),
        error: None,
    });
    assert_eq!(chat.entries.last().unwrap().text, t!("agent-acp-stopped"));
    assert_eq!(chat.unseen, None);
}
