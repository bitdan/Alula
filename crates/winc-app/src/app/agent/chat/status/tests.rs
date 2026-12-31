use crate::app::agent::chat::EntryKind;
use alula_agent::chat::Past;
use alula_agent::chat::{FileChange, ToolAction, ToolOutcome};

#[test]
fn a_resumed_conversation_folds_its_commands_like_a_live_one() {
    let mut app = crate::app::snapshot::blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.agent.chat.get_mut().backend = alula_agent::chat::Backend::Codex;
    let command = |command: &str, exit: i64, output: &str| Past::Tool {
        action: ToolAction::Command(command.into()),
        outcome: ToolOutcome {
            exit: Some(exit),
            status: if exit == 0 { "completed" } else { "failed" }.into(),
            output: output.into(),
        },
    };
    app.agent.chat.get_mut().restore(vec![
        Past::User("README 末尾加一行".into()),
        command(
            r#""C:\Program Files\PowerShell\7\pwsh.exe" -Command 'Add-Content README.md x'"#,
            0,
            "ok",
        ),
        Past::Files(vec![FileChange {
            path: "README.md".into(),
            kind: "update".into(),
            diff: "@@ -1 +1,2 @@\n a\n+x\n".into(),
            original: None,
            written: None,
        }]),
        Past::Assistant("加好了。".into()),
        Past::Review { done: false },
        command("git diff", 1, "fatal"),
        Past::Review { done: true },
        Past::Assistant("没有问题。".into()),
    ]);
    let chat = app.agent.chat.get();
    let tools: Vec<(&str, bool)> = (chat.entries.iter())
        .filter_map(|e| e.tool.as_deref())
        .map(|t| (t.title.as_str(), t.ok))
        .collect();
    assert_eq!(tools.len(), 3);
    assert_eq!(tools[0], ("$ Add-Content README.md x", true));
    assert!(tools[1].0.ends_with("README.md"));
    assert_eq!(tools[2], ("$ git diff", false));
    assert!(chat.changes.is_empty(), "以前的改动不算这次的");
    let users = (chat.entries.iter()).filter(|e| e.kind == EntryKind::User);
    assert_eq!(users.count(), 1);
    drop(chat);
    app.show_agent_chat_tab();
    crate::app::snapshot::shoot_if_asked(&mut app, "agent-restored");
}

#[test]
fn subagent_details_follow_the_clicked_task_and_return_to_the_list() {
    use crate::app::agent::chat::{ChatHit, Strip};
    use crate::app::snapshot::{blank_app, shoot_if_asked};
    use alula_agent::chat::{AgentDetail, Event};
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    app.terminal.width = 320.0;
    app.relayout();
    for n in 0..10 {
        app.agent_chat_event(Event::SubAgent {
            id: n.to_string(),
            title: format!("检查模块 {n}"),
            done: None,
        });
    }
    let click = |app: &mut crate::app::App, hit| {
        let rect = app
            .agent
            .view
            .hits
            .iter()
            .find(|(_, h)| *h == hit)
            .unwrap()
            .0;
        app.click_agent_chat(rect.x + 5.0, rect.y + rect.h / 2.0);
    };
    shoot_if_asked(&mut app, "subagents-closed");
    click(&mut app, ChatHit::Strip(Strip::Agents));
    shoot_if_asked(&mut app, "subagents-list");
    let card = app.agent.view.subagents.card.unwrap();
    assert!(app.scroll_subagents((card.x + 8.0, card.y + 8.0), 90.0));
    shoot_if_asked(&mut app, "subagents-scroll");
    click(&mut app, ChatHit::Subagent(Some(9)));
    assert_eq!(app.agent.view.subagents.selected.as_deref(), Some("9"));
    app.agent_chat_event(Event::SubAgentDetail(
        "9".into(),
        AgentDetail::Activity("Read src/main.rs".into()),
    ));
    shoot_if_asked(&mut app, "subagents-running");
    app.agent_chat_event(Event::SubAgent {
        id: "9".into(),
        title: String::new(),
        done: Some(true),
    });
    app.agent_chat_event(Event::SubAgentDetail(
        "9".into(),
        AgentDetail::Output("output line\n".repeat(50)),
    ));
    shoot_if_asked(&mut app, "subagents-complete");
    assert!(app.agent.chat.get().agents[0].activity.is_empty());
    let card = app.agent.view.subagents.card.unwrap();
    assert!(app.scroll_subagents((card.x + 8.0, card.y + 50.0), 80.0));
    assert_eq!(app.agent.view.subagents.scroll, 80.0);
    click(&mut app, ChatHit::Subagent(None));
    shoot_if_asked(&mut app, "subagents-back");
    assert!(app.agent.view.subagents.selected.is_none());
    click(&mut app, ChatHit::Subagent(Some(9)));
    assert_eq!(app.agent.view.subagents.scroll, 0.0);
}

#[test]
fn outside_click_dismisses_strip_without_swallowing_the_click() {
    use crate::app::agent::AgentFocus;
    use crate::app::agent::chat::{ChatHit, Strip};
    use crate::app::snapshot::{blank_app, paint};
    use crate::app::{App, Focus};
    use alula_agent::chat::{Event, PlanStep, StepStatus};
    use winit::event::MouseButton;

    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    app.relayout();
    app.agent_chat_event(Event::SubAgent {
        id: "a".into(),
        title: "Check".into(),
        done: Some(true),
    });
    app.agent_chat_event(Event::Plan(vec![PlanStep {
        text: "Check".into(),
        status: StepStatus::Active,
    }]));
    let press = |app: &mut App, x, y| {
        app.pointer.mouse = (x, y);
        app.on_mouse_down(MouseButton::Left);
        app.release_button();
        paint(app);
    };
    let click = |app: &mut App, hit| {
        let rect = app
            .agent
            .view
            .hits
            .iter()
            .find(|(_, h)| *h == hit)
            .unwrap()
            .0;
        press(app, rect.x + 6.0, rect.y + rect.h / 2.0);
    };
    paint(&mut app);
    let agents = ChatHit::Strip(Strip::Agents);
    click(&mut app, agents);
    click(&mut app, ChatHit::Subagent(Some(0)));
    let card = app.agent.view.strip_card.unwrap();
    press(&mut app, card.x + 16.0, card.bottom() - 8.0);
    assert_eq!(app.agent.view.subagents.selected.as_deref(), Some("a"));
    let input = app.agent.view.input.view.area;
    press(&mut app, input.x + 5.0, input.y + 5.0);
    assert_eq!(app.agent.view.strip, None);
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Input));
    click(&mut app, agents);
    assert!(app.agent.view.subagents.selected.is_none());
    click(&mut app, agents);
    assert_eq!(app.agent.view.strip, None);
    click(&mut app, agents);
    click(&mut app, ChatHit::Strip(Strip::Plan));
    assert_eq!(app.agent.view.strip, Some(Strip::Plan));
    let transcript = app.agent.view.transcript;
    press(&mut app, transcript.x + 10.0, transcript.y + 10.0);
    assert_eq!(app.agent.view.strip, None);
}
