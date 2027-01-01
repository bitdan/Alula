use super::super::{ChatHit, EntryKind};
use crate::app::App;
use crate::app::snapshot::{blank_app, shoot_if_asked};
use alula_agent::chat::{Backend, Event, Input};

#[test]
fn codex_panel_offers_actions_only_for_the_matching_state() {
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.agent.chat.get_mut().backend = Backend::Codex;
    app.show_agent_chat_tab();
    app.agent.chat.get_mut().saved_loaded = false;
    app.agent
        .chat
        .get_mut()
        .push(EntryKind::User, "为历史会话增加搜索，先给我计划");
    app.agent_chat_event(Event::TurnStarted);
    app.agent_chat_event(Event::Proposal {
        id: "p".into(),
        text: "### 搜索历史会话\n\n1. 在历史菜单里加入搜索框。\n2. 按标题和首条消息筛选。\n3. 测试中文和空结果。".into(),
        done: true,
    });
    let has = |app: &App, action| {
        app.agent.view.hits.iter().any(|(rect, hit)| {
            *hit == action
                && rect.w > 2.0
                && rect.h > 2.0
                && app.agent_chat_hit(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0) == Some(action)
        })
    };
    app.agent.view.input.set_text("也要支持英文");
    shoot_if_asked(&mut app, "codex-queue");
    assert!(has(&app, ChatHit::Steer) && has(&app, ChatHit::Queue));
    assert!(!has(&app, ChatHit::ExecutePlan));
    app.agent_chat_event(Event::TurnDone {
        status: "completed".into(),
        error: None,
    });
    shoot_if_asked(&mut app, "codex-plan");
    assert!(has(&app, ChatHit::RevisePlan) && has(&app, ChatHit::ExecutePlan));
    app.press_agent_chat(ChatHit::RevisePlan);
    assert_eq!(app.agent.chat.get().mode().as_deref(), Some("plan"));
    assert_eq!(app.agent.view.input.text(), "也要支持英文");
    app.agent_chat_event(Event::OpenFailed("thread not found".into()));
    shoot_if_asked(&mut app, "codex-retry");
    assert!(has(&app, ChatHit::RetryOpen) && has(&app, ChatHit::FreshSession));
    assert!(!has(&app, ChatHit::ExecutePlan));
}

#[test]
fn claude_can_queue_or_steer_while_answering() {
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.agent.chat.get_mut().backend = Backend::Claude;
    app.show_agent_chat_tab();
    app.agent.chat.get_mut().saved_loaded = false;
    app.agent.chat.get_mut().flow.begin_turn();
    app.agent.view.input.set_text("再加一个测试");
    shoot_if_asked(&mut app, "claude-queue");
    let hits: Vec<ChatHit> = app.agent.view.hits.iter().map(|(_, hit)| *hit).collect();
    assert!(hits.contains(&ChatHit::Queue), "{hits:?}");
    assert!(hits.contains(&ChatHit::Steer));

    app.agent
        .chat
        .get_mut()
        .flow
        .enqueue("再加一个测试".into(), vec![Input::Text("x".into())]);
    shoot_if_asked(&mut app, "claude-queued");
    assert!(
        app.agent
            .view
            .hits
            .iter()
            .any(|(_, hit)| *hit == ChatHit::SteerNext)
    );
    // 没有进程接受追加，原消息必须留在队首。
    app.press_agent_chat(ChatHit::SteerNext);
    app.flush_agent_queue();
    assert!(
        app.agent.chat.get().flow.next_label().is_some(),
        "waits for the turn"
    );
}

#[test]
fn failed_resume_keeps_its_target_and_draft_when_browsing_menus() {
    let mut app = blank_app(false);
    app.agent.chat.get_mut().backend = Backend::Codex;
    app.agent.chat.get_mut().flow.resume = Some("gone".into());
    app.agent
        .view
        .input
        .set_text("do not send to a different thread");
    app.agent_chat_event(Event::OpenFailed("not found".into()));
    let anchor = cpui_render::Rect::new(0.0, 0.0, 1.0, 1.0);
    app.toggle_agent_menu(super::super::MenuKind::Agent, anchor);
    assert!(app.agent.view.menu.is_some());
    assert_eq!(app.agent.chat.get().flow.resume.as_deref(), Some("gone"));
    assert!(app.agent.chat.get().flow.failed);
    assert_eq!(
        app.agent.view.input.text(),
        "do not send to a different thread"
    );
}
