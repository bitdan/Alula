//! Codex 说它没有「规划」时（见 `alula_agent` 的 `codex::modes`）：各处的权限菜单不再列出它。
//!
//! 正选着它的会话改用「只读」：两者发给 Codex 的审批策略和沙箱完全一样，只少了规划的协作方式，
//! 不会放宽。只改这段会话，用户平时选的不动，换了支持的 Codex 又能用。

use alula_agent::chat::Backend;
use winc_i18n::t;

use super::Session;
use super::session::Effect;

/// 代替「规划」的模式。
pub(super) const INSTEAD: &str = "read-only";

impl Session {
    /// 能选的权限模式，按菜单里的顺序。
    pub(super) fn modes(&self) -> Vec<&'static str> {
        (self.backend.modes().iter().copied())
            .filter(|mode| !(self.lacks_plan() && *mode == "plan"))
            .collect()
    }

    pub(super) fn lacks_plan(&self) -> bool {
        self.no_plan && self.backend == Backend::Codex
    }

    /// Codex 说了支不支持「规划」。
    pub(super) fn plan_mode_known(&mut self, supported: bool) -> Vec<Effect> {
        self.no_plan = !supported;
        // 开着的菜单跟着更新。
        let mut effects = vec![Effect::ModelsChanged];
        // 执行者和追问的权限是固定的。
        if self.lacks_plan()
            && !self.side
            && self.links.worker.is_none()
            && self.settings().mode.as_deref() == Some("plan")
        {
            self.own_mode = Some(Some(INSTEAD.to_owned()));
            if let Some(chat) = &self.chat {
                chat.configure(&self.settings());
            }
            self.save_choices(false);
            effects.push(Effect::Warn(t!(
                "agent-chat-no-plan",
                mode = super::mode_label(Some(INSTEAD))
            )));
        }
        effects
    }
}

#[cfg(test)]
mod tests {
    use alula_agent::chat::{Access, Event, Settings};

    use super::super::saved::{self, Saved};
    use super::*;
    use crate::app::agent::chat::MenuKind;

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
    fn a_codex_without_plan_falls_back_to_read_only_for_this_session() {
        let dir = tempfile::tempdir().unwrap();
        saved::use_file_for_test(Some(dir.path().join("chat.json")));
        let mut chat = codex("plan");
        saved::remember(&chat, None);
        let effects = chat.apply(Event::PlanMode(false));
        assert!(matches!(
            &effects[..],
            [Effect::ModelsChanged, Effect::Warn(_)]
        ));
        assert_eq!(chat.mode().as_deref(), Some("read-only"));
        assert_eq!(chat.access(), Some(Access::Ask));
        assert_eq!(chat.modes(), ["read-only", "auto", "full-access"]);
        // 平时选的没变；重启后这段会话还是只读。
        assert_eq!(chat.settings[&Backend::Codex].mode.as_deref(), Some("plan"));
        let record = Saved::load().sessions.remove(0);
        assert!(record.own_mode);
        assert_eq!(record.settings.unwrap().mode.as_deref(), Some("read-only"));
        // 又报一次：不用再说。
        assert_eq!(chat.apply(Event::PlanMode(false)), [Effect::ModelsChanged]);
        // 换到别家不受影响。
        chat.backend = Backend::Claude;
        assert!(chat.modes().contains(&"plan"));
        saved::use_file_for_test(None);
    }

    #[test]
    fn plan_stays_until_codex_says_otherwise_and_other_modes_are_kept() {
        let mut chat = codex("plan");
        assert!(chat.modes().contains(&"plan"));
        assert_eq!(chat.apply(Event::PlanMode(true)), [Effect::ModelsChanged]);
        assert_eq!(chat.mode().as_deref(), Some("plan"));
        assert!(chat.modes().contains(&"plan"));
        for mode in ["read-only", "auto", "full-access"] {
            let mut chat = codex(mode);
            assert_eq!(chat.apply(Event::PlanMode(false)), [Effect::ModelsChanged]);
            assert_eq!(chat.mode().as_deref(), Some(mode));
            assert!(chat.own_mode.is_none());
            // 新开的一段不用等 Codex 再说一遍；升级以后又有了就放回来。
            assert!(chat.fresh().lacks_plan());
            chat.apply(Event::PlanMode(true));
            assert!(!chat.lacks_plan());
        }
    }

    #[test]
    fn the_menu_picks_what_it_shows() {
        let mut app = crate::app::snapshot::blank_app(false);
        app.agent.chat = codex("auto");
        app.agent.chat.saved_loaded = true;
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
                let mode = app.agent.chat.settings().mode;
                assert_eq!(super::super::mode_label(mode.as_deref()), item.label);
            }
        }
        // 开着的菜单马上跟着变。
        app.agent_chat_event(Event::PlanMode(true));
        let items = &app.agent.view.menu.as_ref().unwrap().items;
        assert!(items.iter().any(|i| i.label == t!("agent-mode-plan")));
    }
}
