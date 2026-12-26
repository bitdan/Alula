use crate::app::agent::chat::MenuKind;
use crate::app::agent::chat::Session;
use alula_agent::chat::Backend;
use alula_agent::chat::{Event, Settings};
use winc_i18n::t;

fn codex(mode: &str) -> Session {
    let mut chat = Session {
        backend: Backend::Codex,
        session: Some("s".into()),
        ..Session::default()
    };
    let settings = Settings {
        mode: Some(mode.into()),
        ..Settings::default()
    };
    chat.settings.insert(Backend::Codex, settings);
    chat
}

#[test]
fn the_menu_picks_what_it_shows() {
    let mut app = crate::app::snapshot::blank_app(false);
    *app.agent.chat.get_mut() = codex("auto");
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    for (supported, name) in [(true, "agent-codex-modes"), (false, "agent-codex-no-plan")] {
        app.agent_chat_event(Event::PlanMode(supported));
        app.agent.view.menu = None;
        app.toggle_agent_menu(MenuKind::Mode, cpui_render::Rect::new(20., 500., 80., 24.));
        let items = app.agent.view.menu.as_ref().unwrap().items.clone();
        let plan = (items.iter()).any(|i| i.label == t!("agent-mode-plan"));
        assert_eq!(plan, supported);
        crate::app::snapshot::shoot_if_asked(&mut app, name);
        // 点每一项得到的就是它写的那个。
        for (at, item) in items.iter().enumerate() {
            app.apply_agent_menu(MenuKind::Mode, at);
            let mode = app.agent.chat.get().settings().mode;
            assert_eq!(super::super::mode_label(mode.as_deref()), item.label);
        }
    }
    // 开着的菜单马上跟着变。
    app.agent_chat_event(Event::PlanMode(true));
    let items = &app.agent.view.menu.as_ref().unwrap().items;
    assert!(items.iter().any(|i| i.label == t!("agent-mode-plan")));
}
