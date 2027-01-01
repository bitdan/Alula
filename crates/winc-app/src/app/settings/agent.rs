//! Agent 设置项的取值、菜单和改动后的处理，以及定位到指定设置项。

use super::*;
use winc_layout::AgentSetting;

/// 填写的 Agent 设置 `setting`（程序路径、Tailscale 地址、接收文件夹）在配置中的值；其余设置项不是文本，不会走到这里。
pub(super) fn path_mut(config: &mut Config, setting: AgentSetting) -> &mut Option<String> {
    match setting {
        AgentSetting::PhoneTailscale => &mut config.agent.phone_tailscale,
        AgentSetting::TransferFolder => &mut config.agent.transfer_folder,
        AgentSetting::CodexPath => &mut config.agent.codex_path,
        AgentSetting::AntigravityPath => &mut config.agent.antigravity_path,
        _ => &mut config.agent.claude_path,
    }
}

impl App {
    /// 填写的 Agent 设置 `setting` 的输入框内容：填写的文字，以及没填写时的提示。
    pub(crate) fn agent_path_field(&self, setting: AgentSetting) -> (Option<String>, &'static str) {
        let config = &self.config.agent;
        let (path, auto) = match setting {
            AgentSetting::PhoneTailscale => (
                &config.phone_tailscale,
                t!("settings-agent-phone-tailscale-auto"),
            ),
            AgentSetting::TransferFolder => (
                &config.transfer_folder,
                t!("settings-agent-transfer-folder-auto"),
            ),
            AgentSetting::CodexPath => (&config.codex_path, t!("settings-agent-codex-auto")),
            AgentSetting::AntigravityPath => (
                &config.antigravity_path,
                t!("settings-agent-antigravity-auto"),
            ),
            _ => (&config.claude_path, t!("settings-agent-claude-auto")),
        };
        (path.clone(), auto)
    }

    /// Agent 设置里的开关 `setting` 是否开着。
    pub(super) fn agent_switch_on(&self, setting: AgentSetting) -> bool {
        match setting {
            AgentSetting::Suggestions => self.config.agent.suggestions == Some(true),
            AgentSetting::Predict => self.config.agent.predict == Some(true),
            AgentSetting::Prewarm => self.config.agent.prewarm != Some(false),
            AgentSetting::Isolate => self.config.agent.isolate != Some(false),
            AgentSetting::Tray => self.config.agent.tray != Some(false),
            AgentSetting::Phone => self.config.agent.phone == Some(true),
            _ => self.config.agent_enabled == Some(true),
        }
    }

    /// 切换 Agent 设置里的开关 `setting`。手机远程的服务由核心按配置启动和停止。
    pub(super) fn set_agent_switch(&mut self, setting: AgentSetting, on: bool) {
        match setting {
            AgentSetting::Suggestions => self.config.agent.suggestions = Some(on),
            AgentSetting::Predict => self.config.agent.predict = Some(on),
            AgentSetting::Prewarm => self.config.agent.prewarm = Some(on),
            AgentSetting::Isolate => self.config.agent.isolate = Some(on),
            AgentSetting::Tray => self.config.agent.tray = Some(on),
            AgentSetting::Phone => self.config.agent.phone = Some(on),
            _ => self.config.agent_enabled = Some(on),
        }
    }

    /// 打开或关掉手机远程。
    pub(in crate::app) fn settings_set_phone(&mut self, on: bool) {
        self.settings_set_switch(Setting::Agent(AgentSetting::Phone), on);
    }

    /// 手机远程的端口。
    pub(super) fn phone_port(&self) -> u16 {
        (self.config.agent.phone_port).unwrap_or(alula_remote::DEFAULT_PORT)
    }

    /// 端口加减 1；加减回默认的端口时不写进配置文件。
    pub(super) fn step_phone_port(&mut self, up: bool) {
        let range = winc_config::AgentConfig::PHONE_PORT_RANGE;
        let next = super::stepper::step(f32::from(self.phone_port()), up, range) as u16;
        self.config.agent.phone_port = (next != alula_remote::DEFAULT_PORT).then_some(next);
    }

    /// 填写的 `value` 不是 Tailscale 地址、不是能用的接收文件夹时在 `setting` 一行说明原因并返回真，
    /// 配置不变；其余设置项不检查。
    pub(super) fn rejects_agent_text(&mut self, setting: Setting, value: Option<&str>) -> bool {
        if setting == Setting::Agent(AgentSetting::TransferFolder)
            && let Some(folder) = value.map(str::trim).filter(|v| !v.is_empty())
        {
            let ready = crate::app::agent::transfer::prepare_folder(folder.as_ref());
            if let Err(problem) = ready {
                self.settings.error = Some((setting, problem));
                self.request_redraw();
                return true;
            }
            return false;
        }
        let wrong = setting == Setting::Agent(AgentSetting::PhoneTailscale)
            && value.is_some_and(|v| winc_config::AgentConfig::tailscale_address(v).is_none());
        if wrong {
            let text = t!("settings-agent-phone-tailscale-invalid").to_owned();
            self.settings.error = Some((setting, text));
            self.request_redraw();
        }
        wrong
    }

    /// 点了 Agent 设置项 `setting` 的按钮或菜单，它在 `control`。
    pub(super) fn press_agent_setting(&mut self, setting: AgentSetting, control: Rect) {
        match setting {
            AgentSetting::ScheduleZone => {
                self.close_settings();
                self.open_overview();
                self.open_schedule_zones();
            }
            AgentSetting::ClearThumbnails => {
                self.settings.selected = Setting::Agent(setting);
                self.clear_chat_thumbnails();
            }
            AgentSetting::PhonePair | AgentSetting::PhoneDevices => {
                self.settings.selected = Setting::Agent(setting);
                self.open_phone_panel(setting == AgentSetting::PhonePair);
            }
            _ => self.open_agent_days_menu(setting, control),
        }
    }

    /// 在选天数的一行 `setting` 的控件 `control` 下方弹出菜单，右边与控件对齐。
    fn open_agent_days_menu(&mut self, setting: AgentSetting, control: Rect) {
        self.settings.selected = Setting::Agent(setting);
        let (_, y) = menu_below(control);
        self.open_context_menu(MenuTarget::AgentDays(setting), (control.right(), y));
    }

    /// 选天数的设置项现在是几天。
    pub(in crate::app) fn agent_days(&self, setting: AgentSetting) -> u16 {
        match setting {
            AgentSetting::Images => {
                (self.config.agent.image_days).unwrap_or(alula_host::media::KEEP_DAYS)
            }
            _ => self.archive_days(),
        }
    }

    /// 在菜单里选了 `days` 天。
    pub(in crate::app) fn set_agent_days(&mut self, setting: AgentSetting, days: u16) {
        match setting {
            AgentSetting::Images => self.config.agent.image_days = Some(days),
            _ => self.config.agent.archive_days = Some(days),
        }
        self.save_config();
        if setting == AgentSetting::Archive {
            self.check_session_archive();
        }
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
            self.settings.selected = SettingsPage::Agent.first(&self.settings.listed);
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
