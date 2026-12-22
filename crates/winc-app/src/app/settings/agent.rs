//! Agent 设置项的取值、菜单和改动后的处理，以及定位到指定设置项。

use super::*;
use winc_layout::AgentSetting;

/// Agent 程序路径 `setting` 在配置中的值；不是路径的设置项不是文本，不会走到这里。
pub(super) fn path_mut(config: &mut Config, setting: AgentSetting) -> &mut Option<String> {
    match setting {
        AgentSetting::CodexPath => &mut config.agent.codex_path,
        AgentSetting::AntigravityPath => &mut config.agent.antigravity_path,
        _ => &mut config.agent.claude_path,
    }
}

impl App {
    /// Agent 程序路径 `setting` 的输入框内容：填写的路径，以及没填写时的提示。
    pub(crate) fn agent_path_field(&self, setting: AgentSetting) -> (Option<String>, &'static str) {
        let config = &self.config.agent;
        let (path, auto) = match setting {
            AgentSetting::CodexPath => (&config.codex_path, t!("settings-agent-codex-auto")),
            AgentSetting::AntigravityPath => (
                &config.antigravity_path,
                t!("settings-agent-antigravity-auto"),
            ),
            _ => (&config.claude_path, t!("settings-agent-claude-auto")),
        };
        (path.clone(), auto)
    }

    /// 在自动归档一行的控件 `control` 下方弹出天数菜单，右边与控件对齐。
    pub(super) fn open_archive_menu(&mut self, setting: Setting, control: Rect) {
        self.settings.selected = setting;
        let (_, y) = menu_below(control);
        self.open_context_menu(MenuTarget::AgentArchive, (control.right(), y));
    }

    /// 要定位的设置项 `setting` 所在的模块关闭时，改为该模块的开关：通知发出后，另一个窗口可能
    /// 已关闭模块。
    pub(super) fn setting_or_module(&self, setting: Setting) -> Setting {
        if setting.page() == SettingsPage::Agent && !self.settings_modules().agent {
            Setting::Agent(AgentSetting::Module)
        } else if setting.is_commit_message() && !self.git_enabled() {
            Setting::GitModule
        } else {
            setting
        }
    }

    /// 采用新配置之后：归档天数变化时重新检查会话；Git 模块关闭后提交信息的选项不再列出，选中的
    /// 是这些选项时改选 Agent 页的第一项。`old` 是原来的配置。
    pub(super) fn agent_config_adopted(&mut self, old: &Config) {
        if old.agent.archive_days != self.config.agent.archive_days {
            self.check_session_archive();
        }
        if self.settings.open && !self.git_enabled() && self.settings.selected.is_commit_message() {
            self.settings.selected = SettingsPage::Agent.first();
        }
    }

    /// 设置窗口有了大小之后，重新滚到打开时指定的设置项：指定时窗口还没建好，高度是 0，
    /// 算出的位置会把这一项滚出可见范围。
    pub(in crate::app) fn settings_reveal_target(&mut self) {
        if self.is_settings_window() && self.settings.open && self.settings.keyboard {
            self.settings.scroll = 0.0;
            self.settings_scroll_into_view();
        }
    }
}
