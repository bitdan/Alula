use super::*;
#[cfg(windows)]
use crate::app::App;
use crate::app::agent::chat::{ChatHit, MenuKind, handoff::MoreAction};
use crate::app::snapshot::{blank_app, shoot_if_asked};
use alula_agent::chat::{Approval, ApprovalKind, Backend, Decision, Event, Remember};
use winc_config::Json;

#[test]
fn login_card_preserves_queue_resume_and_unsent_draft() {
    let mut app = blank_app(false);
    app.agent.chat.saved_loaded = true;
    app.agent.chat.backend = Backend::Antigravity;
    app.show_agent_chat_tab();
    app.agent.view.input.set_text("草稿");
    let chat = &mut app.agent.chat;
    chat.flow.resume = Some("s".into());
    chat.flow.auto_resume = true;
    chat.flow.opening = true;
    chat.queue_for_test("原来的问题");
    assert!(chat.apply(Event::AuthenticationRequired(None)).is_empty());
    assert!(chat.flow.failed && chat.login_required);
    assert_eq!(chat.flow.resume.as_deref(), Some("s"));
    assert!(chat.entries.last().unwrap().text.contains("agy login"));
    assert!(
        chat.entries
            .last()
            .unwrap()
            .text
            .contains(r#""modelProvider": "gemini""#)
    );
    shoot_if_asked(&mut app, "acp-login");
    let has = |hit| app.agent.view.hits.iter().any(|(_, h)| *h == hit);
    assert!(has(ChatHit::Login) && has(ChatHit::RetryOpen));
    assert!(!has(ChatHit::FreshSession));
    assert!(!has(ChatHit::Menu(MenuKind::Model)));
    assert!(!has(ChatHit::Menu(MenuKind::Mode)));
    let command = |backend| login_command(backend, None);
    assert_eq!(command(Backend::Antigravity), "agy login");
    assert_eq!(command(Backend::Claude), "claude auth login");
    assert_eq!(command(Backend::Codex), "codex login");
    let custom = |path: &str| login_command(Backend::Codex, Some(path.as_ref()));
    assert_eq!(custom("D:/bin/codex.cmd"), "D:/bin/codex.cmd login");
    assert_eq!(custom("D:/my bin/codex.cmd"), "codex login");
    app.press_agent_chat(ChatHit::RetryOpen);
    assert_eq!(app.agent.view.input.text(), "草稿");
    assert_eq!(app.agent.chat.flow.waiting[0].shown, "原来的问题");
}

#[test]
fn session_options_follow_the_server_and_offer_carry_out_only() {
    let mut chat = Session {
        backend: Backend::Antigravity,
        session: Some("s".into()),
        ..Session::default()
    };
    assert!(!chat.offers_commands());
    chat.apply(Event::Commands(vec![alula_agent::commands::SlashCommand {
        name: "help".into(),
        description: String::new(),
        hint: String::new(),
        skill: None,
    }]));
    assert!(chat.offers_commands());
    let mut options = SessionOptions::default();
    let choice = Choice {
        value: "v".into(),
        name: "From server".into(),
        description: "Detail".into(),
    };
    options.models.push(choice.clone());
    options.modes.push(choice.clone());
    options.efforts.push(choice);
    options.current = Settings {
        model: Some("v".into()),
        mode: Some("v".into()),
        effort: Some("v".into()),
    };
    chat.apply(Event::SessionOptions(Box::new(options)));
    for kind in [MenuKind::Mode, MenuKind::Model, MenuKind::Effort] {
        assert!(chat.offers(kind));
        let items = chat.session_menu(kind).unwrap();
        assert!(items[0].checked);
        assert_eq!(items[0].label, "From server");
        assert_eq!(items[0].detail, "Detail");
    }
    assert_eq!(chat.model_button(), "From server · From server");
    chat.push(EntryKind::User, "问");
    let more = [
        MoreAction::Rename,
        MoreAction::Pin,
        MoreAction::Fork,
        MoreAction::Export,
        MoreAction::Review,
        MoreAction::Carry(Backend::Claude),
        MoreAction::CarrySummary(Backend::Claude),
        MoreAction::Carry(Backend::Codex),
        MoreAction::CarrySummary(Backend::Codex),
        MoreAction::HandoffFile,
        MoreAction::Delete,
    ];
    assert_eq!(chat.more_actions(), more);
    // 换 Agent 的四种和存成文件并成一行，点开才列出来。
    let items = chat.more_items();
    let switch: Vec<_> = items.iter().filter(|i| i.submenu).collect();
    assert_eq!(items.len(), more.len() - 4);
    assert_eq!(switch.len(), 1);
    assert_eq!(switch[0].label, t!("agent-chat-carry-menu"));
    assert_eq!(chat.carry_items().len(), 5);
    assert_eq!(chat.fresh().settings(), Settings::default());
    chat.stop();
    assert!(!chat.offers_commands());
}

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

#[cfg(windows)]
#[test]
fn discard_uses_the_absolute_path_from_an_acp_diff() {
    use alula_agent::chat::Chat;
    use std::{fs, path::Path, time::Duration};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("edited.txt");
    fs::write(&path, "after").unwrap();
    // 用假进程送出带多余斜杠的真实临时路径，原样经过协议解析、界面记录和丢弃。
    let wire = Json::String(format!(
        "/{}",
        path.display().to_string().replace('\\', "/")
    ));
    let update = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call","toolCallId":"t","status":"completed","content":[{"type":"diff","path":PATH,"oldText":"before","newText":"after"}]}}}"#;
    fs::write(
        dir.path().join("update.json"),
        update.replace("PATH", &wire.compact()),
    )
    .unwrap();
    let script = dir.path().join("fake.cmd");
    fs::write(&script, [
        "@echo off",
        "set /p init=",
        r#"echo {"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{}}}"#,
        "set /p open=",
        r#"echo {"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#,
        "set /p prompt=",
        "type update.json",
        "",
    ].join("\r\n")).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let chat = Chat::start(
        Backend::Antigravity,
        dir.path(),
        &Settings::default(),
        None,
        Some(&script),
        move || {
            let _ = tx.send(());
        },
    )
    .unwrap();
    chat.ask(vec![Input::Text("edit".into())]);
    let files = loop {
        match chat.try_recv() {
            Some(Event::Files(files)) => break files,
            Some(Event::Exited(error)) => panic!("{error:?}"),
            Some(_) => {}
            None => rx.recv_timeout(Duration::from_secs(10)).unwrap(),
        }
    };
    assert!(Path::new(&files[0].path).is_absolute());
    let mut app = App::for_test(Default::default(), Default::default());
    app.agent.chat.dir = dir.path().join("workspace");
    app.agent.chat.files_changed(&files);
    assert_eq!(app.agent.chat.changes[0].path, path);
    assert!(app.discard_agent_change(0));
    assert_eq!(fs::read_to_string(&path).unwrap(), "before");
}

#[test]
fn full_auto_is_offered_in_the_menu_and_not_remembered() {
    let mut app = blank_app(false);
    app.agent.chat.saved_loaded = true;
    app.agent.chat.backend = Backend::Antigravity;
    app.show_agent_chat_tab();
    let mut options = SessionOptions::default();
    let choice = |value: &str, name: &str, description: &str| Choice {
        value: value.into(),
        name: name.into(),
        description: description.into(),
    };
    // agy 实际报的写法。
    options.modes = vec![
        choice(
            "default",
            "Default",
            "Ask before edits and commands, per your permission settings.",
        ),
        choice(
            "accept-edits",
            "Accept edits",
            "Approve file edits in the workspace without asking.",
        ),
        choice("plan", "Plan", "Plan carefully before executing a task."),
        choice(FULL_AUTO, FULL_AUTO, ""),
    ];
    options.efforts = vec![choice("high", "High", ""), choice("xhigh", "Extra", "")];
    options.current.effort = Some("xhigh".into());
    options.current.mode = Some(FULL_AUTO.into());
    let chat = &mut app.agent.chat;
    chat.apply(Event::SessionOptions(Box::new(options)));
    chat.push(EntryKind::User, "跑一下测试");
    let label = t!("agent-mode-bypass");
    assert_eq!(chat.session_mode_label().as_deref(), Some(label));
    let items = chat.session_menu(MenuKind::Mode).unwrap();
    assert_eq!(items[0].label, t!("agent-mode-default"));
    assert_eq!(items[1].label, t!("agent-mode-edits"));
    assert_eq!(items[0].detail, t!("agent-known-mode-ask"));
    assert_eq!(items[1].detail, t!("agent-known-mode-edits"));
    assert_eq!(items[2].detail, t!("agent-known-mode-plan"));
    let efforts = chat.session_menu(MenuKind::Effort).unwrap();
    assert_eq!(efforts[1].label, t!("agent-effort-xhigh"));
    assert!(items[3].checked);
    assert_eq!(items[3].label, label);
    assert_eq!(items[3].detail, t!("agent-mode-bypass-detail"));
    assert_eq!(chat.mode().as_deref(), Some(FULL_AUTO), "按钮用醒目的颜色");
    // 换 Agent、续上、分叉、新会话都不带着它。
    assert_eq!(chat.settings(), Settings::default());
    assert_eq!(chat.fork_settings().mode, None);
    let next = chat.fresh();
    assert_eq!(next.settings(), Settings::default());
    assert_eq!(next.mode(), None);

    shoot_if_asked(&mut app, "acp-full-auto");
    app.press_agent_chat(ChatHit::Menu(MenuKind::Mode));
    shoot_if_asked(&mut app, "acp-full-auto-menu");
    let chat = &mut app.agent.chat;
    chat.stop();
    assert_eq!(chat.settings(), Settings::default());
    chat.reset_session_options();
    assert!(!chat.offers(MenuKind::Mode));
}

/// 菜单上仍勾着原来的模式时又点了它，也要发给 Agent：前一次切换可能还在路上。
#[cfg(windows)]
#[test]
fn picking_the_old_mode_again_cancels_a_pending_full_auto() {
    use alula_agent::chat::Chat;
    use std::{fs, time::Duration};

    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("fake.cmd");
    // 收到第一次切换先改个标题报信，免得 `set /p` 一次读走两行；收到第二次才答复这两次，
    // 少一次就等不到结果。
    fs::write(&script, [
        "@echo off",
        "set /p init=",
        r#"echo {"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{}}}"#,
        "set /p open=",
        r#"echo {"jsonrpc":"2.0","id":2,"result":{"sessionId":"s","configOptions":[{"id":"mode","type":"select","currentValue":"default","options":[{"value":"default"},{"value":"accept-edits"},{"value":"plan"}]}]}}"#,
        "set /p first=",
        r#"echo {"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"session_info_update","title":"got"}}}"#,
        "set /p second=",
        r#"echo {"jsonrpc":"2.0","id":3,"result":{}}"#,
        r#"echo {"jsonrpc":"2.0","id":4,"result":{}}"#,
        "set /p end=",
        "",
    ].join("\r\n")).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let chat = Chat::start(
        Backend::Antigravity,
        dir.path(),
        &Settings::default(),
        None,
        Some(&script),
        move || {
            let _ = tx.send(());
        },
    )
    .unwrap();
    let mut session = Session {
        backend: Backend::Antigravity,
        chat: Some(chat),
        ..Session::default()
    };
    let mut modes = Vec::new();
    while modes.len() < 3 {
        let event = session.chat.as_ref().unwrap().try_recv();
        let Some(event) = event else {
            rx.recv_timeout(Duration::from_secs(10)).expect("没有答复");
            continue;
        };
        let options = matches!(event, Event::SessionOptions(_));
        let first_arrived = matches!(event, Event::SessionTitle(_));
        session.apply(event);
        if first_arrived {
            assert_eq!(session.mode().as_deref(), Some("default"), "菜单还没变");
            assert!(session.pick_session_option(MenuKind::Mode, 0));
        }
        if options {
            modes.push(session.mode().unwrap());
            if modes.len() == 1 {
                session.queue_for_test("排队的问题");
                assert!(session.pick_session_option(MenuKind::Mode, 0));
                assert!(session.flow.automatic(), "没有改变，不用重新确认");
                assert!(session.pick_session_option(MenuKind::Mode, 3));
                assert!(!session.flow.automatic());
            }
        }
    }
    assert_eq!(modes, ["default", "accept-edits", "default"]);
}

#[test]
fn a_finished_plan_offers_to_start_or_revise() {
    for dark in [false, true] {
        let mut app = blank_app(dark);
        app.agent.chat.saved_loaded = true;
        app.agent.chat.backend = Backend::Antigravity;
        app.show_agent_chat_tab();
        app.agent.view.input.set_text("草稿");
        for event in [
            Event::TurnStarted,
            Event::Proposal {
                id: "w".into(),
                text: "## 计划\n\n把第 2 行改成 `TWO`".into(),
                done: true,
            },
            Event::Text("可以开始吗？".into()),
        ] {
            app.agent_chat_event(event);
        }
        app.relayout();
        assert!(
            app.agent_hit_rect(ChatHit::ExecutePlan).is_none(),
            "还没说完"
        );
        app.agent_chat_event(Event::TurnDone {
            status: "completed".into(),
            error: None,
        });
        shoot_if_asked(&mut app, ["agy-plan", "agy-plan-dark"][usize::from(dark)]);
        assert!(app.agent_hit_rect(ChatHit::ExecutePlan).is_some());
        app.press_agent_chat(ChatHit::RevisePlan);
        assert_eq!(app.agent.view.input.text(), "草稿");
        assert!(app.agent.chat.can_use_proposal(), "还没写意见，卡片留着");
        // 不碰 Codex 的权限设置。
        let codex = app.agent.chat.settings.get(&Backend::Codex);
        assert!(codex.is_none_or(|s| s.mode.is_none()));
    }
}
