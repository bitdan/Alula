//! Agent 的设置项：键名、名称、说明、控件，以及 Agent 页的分组。
//!
//! 上游的 [`Setting`] 只有 [`Setting::Agent`] 一项，各处的 `match` 都转到这里。

use super::*;

/// 自动归档菜单里的闲置天数，0 表示从不。
const ARCHIVE_DAYS: [u16; 6] = [0, 1, 2, 7, 14, 30];

/// 图片保留时间菜单里的天数，0 表示一直保留。
const IMAGE_DAYS: [u16; 3] = [30, 90, 0];

/// 天数 `days` 在菜单和设置中的名称。
fn days_label(days: u16) -> &'static str {
    match days {
        1 => t!("settings-archive-one"),
        _ => kept(&t!("settings-archive-days", count = days as usize)),
    }
}

/// 一个 Agent 设置项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentSetting {
    /// 打开空白会话时提前启动 Agent（`agent.prewarm`）。
    Prewarm,
    /// 新聊天默认使用独立工作树。
    Isolate,
    /// 全部定时任务的时区。
    ScheduleZone,
    /// Agent 接入的开关（`agent.enabled`），列在「模块」页。
    Module,
    /// 会话闲置多少天后自动归档（`agent.autoArchiveDays`）。
    Archive,
    /// 对话里的图片保留多少天（`agent.keepImageDays`）。
    Images,
    /// 清理当前窗口的缩略图。清理不改变保留天数。
    ClearThumbnails,
    /// Claude Code 和 Codex 原生后续建议。
    Suggestions,
    /// 为 Antigravity 单独请求 Claude 预测。
    Predict,
    /// 关掉最后一个窗口后留在托盘（`agent.stayInTray`），只在 Windows 上列出。
    Tray,
    /// 手机远程的开关（`agent.phoneRemote`）。
    Phone,
    /// 手机远程的端口（`agent.phonePort`）。
    PhonePort,
    /// 这台电脑的 Tailscale 地址（`agent.phoneTailscaleAddress`），写进配对二维码。
    PhoneTailscale,
    /// 「连接新设备」按钮。
    PhonePair,
    /// 「管理」已配对的设备的按钮。
    PhoneDevices,
    /// 互传收到的文件放在哪里（`agent.transferFolder`）。
    TransferFolder,
    /// Claude 的命令行程序（`agent.claudePath`）。
    ClaudePath,
    /// Codex 的命令行程序（`agent.codexPath`）。
    CodexPath,
    /// Antigravity 的命令行程序（`agent.antigravityPath`）。
    AntigravityPath,
}

impl AgentSetting {
    /// 见 [`Setting::key`]。
    pub(super) fn key(self) -> Option<&'static str> {
        Some(match self {
            Self::Prewarm => "agent.prewarm",
            Self::Isolate => "agent.isolate",
            Self::Module => "agent.enabled",
            Self::Archive => "agent.autoArchiveDays",
            Self::Images => "agent.keepImageDays",
            Self::Suggestions => "agent.promptSuggestions",
            Self::Predict => "agent.predictWithClaude",
            Self::Tray => "agent.stayInTray",
            Self::Phone => "agent.phoneRemote",
            Self::PhonePort => "agent.phonePort",
            Self::PhoneTailscale => "agent.phoneTailscaleAddress",
            Self::ScheduleZone | Self::ClearThumbnails | Self::PhonePair | Self::PhoneDevices => {
                return None;
            }
            Self::TransferFolder => "agent.transferFolder",
            Self::ClaudePath => "agent.claudePath",
            Self::CodexPath => "agent.codexPath",
            Self::AntigravityPath => "agent.antigravityPath",
        })
    }

    /// 见 [`Setting::label`]。
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Prewarm => t!("settings-agent-prewarm"),
            Self::Isolate => t!("settings-agent-isolate"),
            Self::Module => t!("settings-agent-module"),
            Self::Archive => t!("settings-agent-archive"),
            Self::ScheduleZone => t!("schedule-zone"),
            Self::ClearThumbnails => t!("settings-agent-thumbnails"),
            Self::Images => t!("settings-agent-images"),
            Self::Suggestions => t!("settings-agent-suggestions"),
            Self::Predict => t!("settings-agent-predict"),
            Self::Tray => t!("settings-agent-tray"),
            Self::Phone => t!("settings-agent-phone"),
            Self::PhonePort => t!("settings-agent-phone-port"),
            Self::PhoneTailscale => t!("settings-agent-phone-tailscale"),
            Self::PhonePair => t!("settings-agent-phone-pair"),
            Self::PhoneDevices => t!("settings-agent-phone-devices"),
            Self::TransferFolder => t!("settings-agent-transfer-folder"),
            Self::ClaudePath => t!("settings-agent-claude"),
            Self::CodexPath => t!("settings-agent-codex"),
            Self::AntigravityPath => t!("settings-agent-antigravity"),
        }
    }

    /// 见 [`Setting::description`]。
    pub(super) fn description(self) -> &'static str {
        match self {
            Self::Prewarm => t!("settings-agent-prewarm-desc"),
            Self::Isolate => t!("settings-agent-isolate-desc"),
            Self::Module => t!("settings-agent-module-desc"),
            Self::Archive => t!("settings-agent-archive-desc"),
            Self::ScheduleZone => t!("schedule-zone-help"),
            Self::ClearThumbnails => t!("settings-agent-thumbnails-desc"),
            Self::Images => t!("settings-agent-images-desc"),
            Self::Suggestions => t!("settings-agent-suggestions-desc"),
            Self::Predict => t!("settings-agent-predict-desc"),
            Self::Tray => t!("settings-agent-tray-desc"),
            Self::Phone => t!("settings-agent-phone-desc"),
            Self::PhonePort => t!("settings-agent-phone-port-desc"),
            Self::PhoneTailscale => t!("settings-agent-phone-tailscale-desc"),
            Self::PhonePair => t!("settings-agent-phone-pair-desc"),
            Self::PhoneDevices => t!("settings-agent-phone-devices-desc"),
            Self::TransferFolder => t!("settings-agent-transfer-folder-desc"),
            Self::ClaudePath | Self::CodexPath | Self::AntigravityPath => {
                t!("settings-agent-path-desc")
            }
        }
    }

    /// 见 [`Setting::control`]。
    pub(super) fn control(self) -> SettingControl {
        match self {
            Self::Prewarm
            | Self::Isolate
            | Self::Module
            | Self::Suggestions
            | Self::Predict
            | Self::Tray
            | Self::Phone => SettingControl::Switch,
            Self::PhonePort => SettingControl::Stepper,
            Self::ScheduleZone | Self::ClearThumbnails | Self::PhonePair | Self::PhoneDevices => {
                SettingControl::Button
            }
            Self::Archive | Self::Images => SettingControl::Choice,
            Self::PhoneTailscale
            | Self::TransferFolder
            | Self::ClaudePath
            | Self::CodexPath
            | Self::AntigravityPath => SettingControl::Command,
        }
    }

    /// 按钮上的字；不是按钮的为空。
    pub fn button(self) -> &'static str {
        match self {
            Self::ScheduleZone => t!("schedule-zone-pick"),
            Self::ClearThumbnails => t!("settings-agent-thumbnails-button"),
            Self::PhonePair => t!("settings-agent-phone-pair-button"),
            Self::PhoneDevices => t!("settings-agent-phone-devices-button"),
            _ => "",
        }
    }

    /// 选天数的菜单里有哪些；不是选天数的为空。
    pub fn days(self) -> &'static [u16] {
        match self {
            Self::Archive => &ARCHIVE_DAYS,
            Self::Images => &IMAGE_DAYS,
            _ => &[],
        }
    }

    /// 选了 `days` 天时显示的名称。
    pub fn days_label(self, days: u16) -> &'static str {
        match (self, days) {
            (Self::Images, 0) => t!("settings-agent-images-always"),
            (_, 0) => t!("settings-archive-never"),
            _ => days_label(days),
        }
    }

    /// 见 [`Setting::page`]。
    pub(super) fn page(self) -> SettingsPage {
        match self {
            Self::Module => SettingsPage::Modules,
            _ => SettingsPage::Agent,
        }
    }
}

impl Setting {
    /// 是否为 Agent 填写的文本：命令行程序的路径、Tailscale 地址或接收文件夹。
    pub(super) fn is_agent_path(self) -> bool {
        matches!(self, Self::Agent(agent) if agent.control() == SettingControl::Command)
    }

    /// 是否为生成提交信息的选项：由 Agent 生成，因此列在 Agent 页；Git 模块关闭时不列出。
    pub fn is_commit_message(self) -> bool {
        matches!(self, Self::GitGenerateCommitMessage | Self::AiCommitPrompt)
    }

    /// Agent 页的选项在其他界面语言中的名称是否含有 `query`；其余设置项为否。
    pub(super) fn matches_other_locale(self, query: &str) -> bool {
        let id = match self {
            Self::Agent(AgentSetting::Prewarm) => "settings-agent-prewarm",
            Self::Agent(AgentSetting::Isolate) => "settings-agent-isolate",
            Self::Agent(AgentSetting::Module) => "settings-agent-module",
            Self::Agent(AgentSetting::ScheduleZone) => "schedule-zone",
            Self::Agent(AgentSetting::Suggestions) => "settings-agent-suggestions",
            Self::Agent(AgentSetting::Predict) => "settings-agent-predict",
            Self::Agent(AgentSetting::Tray) => "settings-agent-tray",
            Self::Agent(AgentSetting::Archive) => "settings-agent-archive",
            Self::Agent(AgentSetting::ClearThumbnails) => "settings-agent-thumbnails",
            Self::Agent(AgentSetting::Images) => "settings-agent-images",
            Self::Agent(
                AgentSetting::Phone
                | AgentSetting::PhonePort
                | AgentSetting::PhoneTailscale
                | AgentSetting::PhonePair
                | AgentSetting::PhoneDevices
                | AgentSetting::TransferFolder,
            ) => "settings-group-agent-phone",
            Self::Agent(_) => "settings-group-agent-programs",
            Self::GitGenerateCommitMessage => "settings-git-generate-commit-message",
            Self::AiCommitPrompt => "settings-ai-commit-prompt",
            _ => return false,
        };
        winc_i18n::matches_other_locales(id, query)
    }
}

impl SettingsPage {
    /// 同 [`Self::sections`]，Git 模块关闭（`git` 为否）时去掉提交信息的选项。
    pub(super) fn shown(self, listed: &Listed, git: bool) -> Vec<Section> {
        let mut sections = self.sections(listed);
        if !git {
            sections.retain(|section| !section.items.iter().any(|item| item.is_commit_message()));
        }
        sections
    }
}

/// Agent 页的各组设置项。
pub(super) fn sections() -> Vec<Section> {
    let group = |title, items| Section {
        title: Some(title),
        items,
    };
    vec![
        group(
            t!("settings-group-agent-sessions"),
            // 其他系统上没有可靠的托盘。
            [
                AgentSetting::ScheduleZone,
                AgentSetting::Suggestions,
                AgentSetting::Predict,
                AgentSetting::Prewarm,
                AgentSetting::Isolate,
                AgentSetting::Archive,
                AgentSetting::Images,
                AgentSetting::ClearThumbnails,
            ]
            .into_iter()
            .chain(cfg!(windows).then_some(AgentSetting::Tray))
            .map(Setting::Agent)
            .collect(),
        ),
        group(
            t!("settings-group-agent-phone"),
            vec![
                Setting::Agent(AgentSetting::Phone),
                Setting::Agent(AgentSetting::PhonePort),
                Setting::Agent(AgentSetting::PhoneTailscale),
                Setting::Agent(AgentSetting::PhonePair),
                Setting::Agent(AgentSetting::PhoneDevices),
                Setting::Agent(AgentSetting::TransferFolder),
            ],
        ),
        group(
            t!("settings-group-agent-programs"),
            vec![
                Setting::Agent(AgentSetting::ClaudePath),
                Setting::Agent(AgentSetting::CodexPath),
                Setting::Agent(AgentSetting::AntigravityPath),
            ],
        ),
        group(
            t!("settings-group-git-commit-message"),
            vec![Setting::GitGenerateCommitMessage, Setting::AiCommitPrompt],
        ),
    ]
}
