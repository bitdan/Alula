use super::super::ChatHit;
use crate::app::App;
use alula_agent::chat::{Approval, ApprovalKind, Decision, Event, Permission, Remember};
use winc_config::Json;

fn approval(id: Json) -> Approval {
    Approval {
        id,
        what: ApprovalKind::Permissions {
            permissions: vec![
                Permission::Read("C:/source".into()),
                Permission::Write("C:/output".into()),
                Permission::Network,
            ],
            reason: None,
        },
        remember: Remember::No,
        decisions: vec![Decision::Allow, Decision::Deny],
    }
}

#[test]
fn resolving_a_request_does_not_retarget_old_buttons_to_the_next_card() {
    let mut app = crate::app::snapshot::blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    let mut chat = app.agent.chat.get_mut();
    chat.approvals.push_back(approval(Json::Number(1.0)));
    chat.approvals.push_back(approval(Json::Number(2.0)));
    drop(chat);
    crate::app::snapshot::shoot_if_asked(&mut app, "agent-two-approvals");
    let at = |app: &App, wanted: ChatHit| {
        let (rect, _) = (app.agent.view.hits.iter())
            .find(|(_, hit)| *hit == wanted)
            .unwrap();
        app.agent_chat_hit(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    };
    let allow = ChatHit::Approve(Decision::Allow);
    assert_eq!(at(&app, allow), Some(allow));
    app.agent_chat_event(Event::Resolved(Json::Number(1.0)));
    assert_eq!(app.agent.chat.get().approvals.len(), 1);
    assert_eq!(app.agent.chat.get().approvals[0].id, Json::Number(2.0));
    assert_ne!(at(&app, allow), Some(allow), "drawn for the first request");
    assert_eq!(at(&app, ChatHit::Send), Some(ChatHit::Send));
    crate::app::snapshot::shoot_if_asked(&mut app, "agent-next-approval");
    assert_eq!(at(&app, allow), Some(allow), "redrawn for the second");
}
