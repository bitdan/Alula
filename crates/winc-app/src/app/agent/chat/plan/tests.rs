use super::super::ChatHit;
use crate::app::agent::AgentFocus;
use crate::app::agent::chat::EntryKind;
use crate::app::snapshot::{blank_app, shoot_if_asked};
use crate::app::{App, Focus};
use alula_agent::chat::{Approval, Event, Remember};
use alula_agent::chat::{ApprovalKind, Decision};
use winc_config::Json;

fn plan() -> [Event; 2] {
    let id = Json::String("p1".into());
    [
        Event::Proposal {
            id: "p1".into(),
            text: "## 计划\n\n1. 新建 `hello.txt`\n2. 读一遍确认".into(),
            done: true,
        },
        Event::Approval(Approval {
            id,
            what: ApprovalKind::Plan,
            remember: Remember::Session,
            decisions: vec![Decision::AllowAndRemember, Decision::Allow, Decision::Deny],
        }),
    ]
}

#[test]
fn a_plan_offers_two_ways_to_start_and_keeps_waiting_while_revising() {
    for dark in [false, true] {
        let mut app = blank_app(dark);
        app.agent.chat.get_mut().saved_loaded = true;
        app.show_agent_chat_tab();
        for event in plan() {
            app.agent_chat_event(event);
        }
        let name = ["agent-claude-plan", "agent-claude-plan-dark"][usize::from(dark)];
        shoot_if_asked(&mut app, name);
        let has = |hit| app.agent.view.hits.iter().any(|(_, h)| *h == hit);
        for decision in [Decision::AllowAndRemember, Decision::Allow, Decision::Deny] {
            assert!(has(ChatHit::Approve(decision)), "{decision:?}");
        }
        assert!(!has(ChatHit::ExecutePlan), "那是 Codex 的");
        app.click_agent_approval(Decision::Deny);
        assert!(app.agent.chat.get().plan_waiting(), "写好意见才拒绝");
        assert_eq!(app.focus, Focus::Agent(AgentFocus::Input));
    }
}

#[test]
fn a_plan_taken_back_leaves_no_card_and_the_text_stays_unsent() {
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    for event in plan() {
        app.agent_chat_event(event);
    }
    // 没有进程（已经退出）：意见没有发出去，不能当成发过的。
    assert!(!app.revise_agent_plan("写短一点"));
    assert!(!app.agent.chat.get().plan_waiting());
    let said = |app: &App| {
        (app.agent.chat.get().entries.iter())
            .filter(|e| e.kind == EntryKind::User)
            .count()
    };
    assert_eq!(said(&app), 0);
    assert!(!app.revise_agent_plan("没有计划"), "当作普通的提问");
}
