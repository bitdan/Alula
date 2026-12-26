use alula_agent::chat::context::{Category, CategoryName, Details, Kind};
use alula_agent::chat::{Backend, ContextUsage, Event};
use cpui_render::Rect;
use winit::event::MouseScrollDelta;

use super::super::{ChatHit, EntryKind, MenuKind};
use crate::app::App;
use crate::app::snapshot::{blank_app, paint, shoot_if_asked};

const BUTTON: ChatHit = ChatHit::Menu(MenuKind::Context);

fn app_for(backend: Backend) -> App {
    let mut app = blank_app(backend == Backend::Codex);
    app.agent.chat.get_mut().saved_loaded = true;
    app.agent.chat.get_mut().backend = backend;
    app.show_agent_chat_tab();
    app.agent
        .chat
        .get_mut()
        .push_for_test(EntryKind::User, "检查这次修改");
    app.agent
        .chat
        .get_mut()
        .apply(Event::Session("demo".into()));
    app
}

fn summary() -> ContextUsage {
    ContextUsage {
        used: 269_000,
        max: Some(400_000),
        percent: Some(67),
        ..Default::default()
    }
}

fn claude() -> ContextUsage {
    use CategoryName::*;
    ContextUsage {
        auto_compact_at: Some(367_000),
        categories: [
            (SystemPrompt, 2861, Kind::Used),
            (SystemTools, 12536, Kind::Used),
            (McpTools, 7195, Kind::Used),
            (McpInstructions, 88, Kind::Used),
            (CustomAgents, 850, Kind::Used),
            (MemoryFiles, 974, Kind::Used),
            (Skills, 6827, Kind::Used),
            (Messages, 237669, Kind::Used),
            (Buffer, 33000, Kind::Buffer),
            (Free, 98000, Kind::Free),
            (McpTools, 1267, Kind::Deferred),
            (SystemTools, 9316, Kind::Deferred),
        ]
        .into_iter()
        .map(|(name, tokens, kind)| Category { name, tokens, kind })
        .collect(),
        details: vec![
            Details {
                name: McpTools,
                items: vec![
                    ("mcp__docs__search".into(), 5120),
                    ("mcp__docs__read".into(), 2075),
                ],
            },
            Details {
                name: MemoryFiles,
                items: vec![(
                    "/workspace/projects/a-rather-long-folder-name/another-folder/CLAUDE.md".into(),
                    974,
                )],
            },
            Details {
                name: CustomAgents,
                items: vec![("reviewer".into(), 850)],
            },
            Details {
                name: Skills,
                items: vec![("review".into(), 6827)],
            },
        ],
        ..summary()
    }
}

fn click(app: &mut App, hit: ChatHit) {
    let Rect { x, y, w, h } = app.agent_hit_rect(hit).unwrap_or_else(|| panic!("{hit:?}"));
    assert!(app.click_agent_chat(x + w / 2.0, y + h / 2.0));
}

#[test]
fn usage_needs_data_and_spare_room_without_moving_the_dropdowns() {
    let mut app = app_for(Backend::Codex);
    app.terminal.width = 280.0;
    app.agent.chat.get_mut().model = Some("example-long-model-name".into());
    app.agent.chat.get_mut().agent_mode = Some("example-permission-profile".into());
    paint(&mut app);
    assert!(app.agent_hit_rect(BUTTON).is_none());
    let controls = |app: &App| {
        [MenuKind::Agent, MenuKind::Model, MenuKind::Mode]
            .map(|kind| app.agent_hit_rect(ChatHit::Menu(kind)).unwrap())
    };
    let before = controls(&app);
    app.agent
        .chat
        .get_mut()
        .apply(Event::Context(Box::new(ContextUsage {
            used: 27000,
            ..Default::default()
        })));
    paint(&mut app);
    assert_eq!(controls(&app), before);
    assert!(app.agent_hit_rect(BUTTON).is_none(), "{before:?}");
    app.terminal.width = 550.0;
    paint(&mut app);
    assert!(app.agent_hit_rect(BUTTON).unwrap().right() < controls(&app)[0].x);
    app.agent.chat.get_mut().stop();
    paint(&mut app);
    assert!(app.agent_hit_rect(BUTTON).is_none());
}

#[test]
fn the_row_below_the_input_tightens_before_it_overlaps() {
    let kinds = [MenuKind::Agent, MenuKind::Model, MenuKind::Mode];
    let mut gaps = Vec::new();
    for (width, name) in [
        (280.0, "agent-options-narrow"),
        (380.0, "agent-options-medium"),
        (700.0, "agent-options-wide"),
    ] {
        let mut app = app_for(Backend::Codex);
        app.terminal.width = width;
        app.agent.chat.get_mut().model = Some("gpt-example".into());
        app.agent.chat.get_mut().agent_mode = Some("full-access".into());
        paint(&mut app);
        let controls =
            |app: &App| kinds.map(|kind| app.agent_hit_rect(ChatHit::Menu(kind)).unwrap());
        let before = controls(&app);
        app.agent
            .chat
            .get_mut()
            .apply(Event::Context(Box::new(summary())));
        shoot_if_asked(&mut app, name);
        let row = controls(&app);
        assert_eq!(row, before, "{name}");
        assert!(row[0].right() < row[1].x && row[1].right() < row[2].x);
        assert!(row[2].right() <= app.agent.view.area.right() - 12.0 + 0.1);
        if let Some(usage) = app.agent_hit_rect(BUTTON) {
            assert!(usage.right() < row[0].x, "{name}");
        }
        gaps.push(row[1].x - row[0].right());
    }
    assert!(gaps[0] < gaps[2], "{gaps:?}");
}

#[test]
fn claude_panel_expands_scrolls_and_blocks_compaction_while_busy() {
    let mut app = app_for(Backend::Claude);
    app.agent
        .chat
        .get_mut()
        .apply(Event::Context(Box::new(claude())));
    paint(&mut app);
    click(&mut app, BUTTON);
    paint(&mut app);
    let group = ChatHit::ContextGroup(0);
    click(&mut app, group);
    paint(&mut app);
    click(&mut app, ChatHit::ContextGroup(1));
    shoot_if_asked(&mut app, "agent-context");
    assert_eq!(
        app.agent.view.context.expanded,
        [CategoryName::McpTools, CategoryName::MemoryFiles]
    );
    let compact = app.agent_hit_rect(ChatHit::Compact).unwrap();
    assert!(
        app.agent_hit_rect(ChatHit::MenuBody).unwrap().bottom()
            < app.agent_hit_rect(BUTTON).unwrap().y
    );
    app.agent.chat.get_mut().apply(Event::TurnStarted);
    // 还没重画时旧按钮也不能生效。
    click(&mut app, ChatHit::Compact);
    paint(&mut app);
    assert!(app.agent_hit_rect(ChatHit::Compact).is_none());
    assert_eq!(
        app.agent_chat_hit(compact.x + 2.0, compact.y + 2.0),
        Some(ChatHit::MenuBody)
    );
    assert!(app.agent.view.menu.is_some());
    click(&mut app, group);
    assert_eq!(app.agent.view.context.expanded, [CategoryName::MemoryFiles]);
    let mut updated = claude();
    updated.details[0]
        .items
        .extend((0..60).map(|i| (format!("tool_{i}"), 1)));
    app.agent
        .chat
        .get_mut()
        .apply(Event::Context(Box::new(updated)));
    paint(&mut app);
    click(&mut app, group);
    paint(&mut app);
    let card = app.agent_hit_rect(ChatHit::MenuBody).unwrap();
    assert!(app.agent_chat_wheel(
        (card.x + 10.0, card.y + 10.0),
        MouseScrollDelta::LineDelta(0.0, -2.0)
    ));
    paint(&mut app);
    assert!(app.agent.view.context.scroll.get() > 0.0);
    assert!(app.agent.view.follow);
}

#[test]
fn codex_panel_only_has_the_summary_and_compact_action() {
    let mut app = app_for(Backend::Codex);
    app.agent
        .chat
        .get_mut()
        .apply(Event::Context(Box::new(summary())));
    paint(&mut app);
    click(&mut app, BUTTON);
    shoot_if_asked(&mut app, "agent-context-codex");
    assert!(app.agent_hit_rect(ChatHit::ContextGroup(0)).is_none());
    assert!(app.agent_hit_rect(ChatHit::Compact).is_some());
    assert!(app.agent_hit_rect(ChatHit::MenuBody).unwrap().h < 150.0);
    click(&mut app, BUTTON);
    assert!(app.agent.view.menu.is_none());
}

#[test]
fn an_unused_session_stays_reusable_after_reporting_its_usage() {
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    let id = app.agent.chat.get().id;
    app.agent
        .chat
        .get_mut()
        .apply(Event::Context(Box::new(claude())));
    app.new_agent_session();
    assert_eq!(app.agent.chat.get().id, id);
}

#[test]
fn usage_stays_with_parked_sessions_and_is_cleared_on_switch() {
    let mut app = app_for(Backend::Claude);
    let id = app.agent.chat.get().id;
    app.agent
        .chat
        .get_mut()
        .apply(Event::Context(Box::new(claude())));
    app.new_agent_session();
    assert!(app.agent.chat.get().context.is_none());
    let parked = {
        let mut hub = app.link.shared.agents.borrow_mut();
        let parked = hub.parked_mut().find(|s| s.id == id).unwrap();
        parked.apply(Event::Context(Box::new(summary())));
        hub.take_id(id).unwrap()
    };
    app.show_agent_session(parked);
    assert_eq!(app.agent.chat.get().context.as_deref(), Some(&summary()));
    app.agent
        .chat
        .get_mut()
        .apply(Event::Session("next".into()));
    assert!(app.agent.chat.get().context.is_none());
    app.agent
        .chat
        .get_mut()
        .apply(Event::Context(Box::new(claude())));
    app.switch_agent(Backend::Codex);
    assert!(app.agent.chat.get().context.is_none());
    app.agent
        .chat
        .get_mut()
        .apply(Event::Context(Box::new(summary())));
    app.new_agent_chat();
    assert!(app.agent.chat.get().context.is_none());
}

#[test]
fn antigravity_compacts_only_when_the_session_offers_it() {
    let mut app = app_for(Backend::Antigravity);
    app.agent
        .chat
        .get_mut()
        .apply(Event::Context(Box::new(summary())));
    paint(&mut app);
    click(&mut app, BUTTON);
    let offered = |app: &App| {
        app.agent
            .view
            .hits
            .iter()
            .any(|(_, h)| *h == ChatHit::Compact)
    };
    assert!(!offered(&app), "会话没有这个命令");
    shoot_if_asked(&mut app, "acp-compact-unavailable");
    let command = |name: &str| alula_agent::commands::SlashCommand {
        name: name.into(),
        description: String::new(),
        hint: String::new(),
        skill: None,
    };
    let more = super::super::handoff::MoreAction::Compact;
    assert!(!app.agent.chat.get().more_actions().contains(&more));
    app.agent
        .chat
        .get_mut()
        .apply(Event::Commands(vec![command("compact")]));
    paint(&mut app);
    assert!(offered(&app));
    assert!(app.agent.chat.get().more_actions().contains(&more));
    shoot_if_asked(&mut app, "acp-compact");

    app.agent.chat.get_mut().compaction_requested();
    paint(&mut app);
    assert!(app.agent.chat.get().busy() && !offered(&app), "正在压缩");
    assert!(!app.agent.chat.get().more_actions().contains(&more));
    app.agent.chat.get_mut().apply(Event::Compaction(true));
    app.agent.chat.get_mut().apply(Event::TurnDone {
        status: "completed".into(),
        error: None,
    });
    assert!(!app.agent.chat.get().busy() && app.agent.chat.get().can_compact());
    let texts: Vec<_> = app
        .agent
        .chat
        .get()
        .entries
        .iter()
        .map(|e| e.text.as_str())
        .collect();
    assert!(texts.contains(&winc_i18n::t!("agent-chat-compacting")));
    assert!(texts.contains(&winc_i18n::t!("agent-chat-compacted-later")));
    app.close_agent_menu();
    shoot_if_asked(&mut app, "acp-compacted");
}
