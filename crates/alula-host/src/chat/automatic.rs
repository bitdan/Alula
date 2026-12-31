//! 新对话单独选择自动编辑，保留各 Agent 原有的设置供续聊使用。
use super::Session;
use alula_agent::chat::{Backend, Settings};

impl Session {
    /// 只在新建空白对话时调用。agy 在握手后以实际返回的选项为准。
    pub fn select_automatic_mode(&mut self) {
        let mode = match self.backend {
            Backend::Claude => "acceptEdits",
            Backend::Codex => "auto",
            Backend::Antigravity => return,
        };
        self.own_mode = Some(Some(mode.into()));
    }

    /// agy 只在新连接握手时请求自动编辑，界面始终以它确认的模式为准。
    pub(crate) fn launch_settings(&self, resume: Option<&str>) -> Settings {
        let mut settings = self.settings();
        if self.backend == Backend::Antigravity
            && resume.is_none()
            && self.pending_fork().is_none()
            && !self.side
            && self.links.worker.is_none()
        {
            settings.mode = Some("accept-edits".into());
        }
        settings
    }
}

#[test]
fn automatic_mode_is_local_to_the_new_chat() {
    for (backend, expected) in [
        (Backend::Claude, "acceptEdits"),
        (Backend::Codex, "auto"),
        (Backend::Antigravity, "accept-edits"),
    ] {
        let mut chat = Session {
            backend,
            ..Session::default()
        };
        chat.settings_mut().mode = Some("plan".into());
        chat.select_automatic_mode();
        assert_eq!(chat.launch_settings(None).mode.as_deref(), Some(expected));
        if backend == Backend::Antigravity {
            assert_eq!(chat.launch_settings(Some("existing")).mode, None);
            assert_eq!(chat.settings().mode, None);
        }
        assert_eq!(chat.settings[&backend].mode.as_deref(), Some("plan"));
    }
}
