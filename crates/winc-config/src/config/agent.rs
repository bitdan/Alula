//! 配置文件中 `agent` 一节：各 Agent 的程序路径、会话的归档，以及读写规则。

use std::net::IpAddr;

use super::fields::{read_bool, read_number, read_string};
use super::*;

/// `agent` 一节中模块开关以外的设置；开关见 [`Config::agent_enabled`]。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AgentConfig {
    /// 新聊天默认使用独立工作树。
    pub isolate: Option<bool>,
    /// 打开空白聊天面板时提前启动 Agent，默认开。
    pub prewarm: Option<bool>,
    /// 闲置多少天后归档会话，0 表示从不。
    pub archive_days: Option<u16>,
    /// 对话里的图片保留多少天，0 表示一直保留；没写时是 30 天。
    pub image_days: Option<u16>,
    /// Agent 面板启动 Claude 用的程序路径；没写时在 `PATH` 里找 `claude`。
    pub claude_path: Option<String>,
    /// Agent 面板启动 Codex 用的程序路径；没写时在 `PATH` 里找 `codex`。
    pub codex_path: Option<String>,
    /// Claude Code 和 Codex 原生后续建议，默认关。
    pub suggestions: Option<bool>,
    /// 为 Antigravity 单独请求 Claude 预测，默认关。
    pub predict: Option<bool>,
    /// 关掉最后一个窗口后，有会话没做完或开着手机远程时留在托盘（Windows），默认开。
    pub tray: Option<bool>,
    /// 手机远程的开关（见 `alula-remote`），默认关。
    pub phone: Option<bool>,
    /// 手机远程监听的端口，没写时用约定的默认端口。
    pub phone_port: Option<u16>,
    /// 这台电脑的 Tailscale 地址：代理软件内置的 Tailscale 没有网卡，找不到它的地址，由用户填写。
    pub phone_tailscale: Option<String>,
    /// 互传收到的文件放在哪里（见 `alula-host` 的 `phone::transfer`）；没写时是系统「下载」目录下的 `Alula`。写得
    /// 不对时原样留着，由用的地方说明：当成没写就悄悄换了地方。
    pub transfer_folder: Option<String>,
    /// 用户指定的 Antigravity 程序或启动脚本；未设置时在 `PATH` 中查找 `agy`。
    pub antigravity_path: Option<String>,
}

impl AgentConfig {
    /// 手机远程能用的端口：1024 以下的在有的系统上要管理员权限。
    pub const PHONE_PORT_RANGE: std::ops::RangeInclusive<f32> = 1024.0..=65535.0;

    /// 把 `text` 读成 Tailscale 分配的地址（`100.64.0.0/10`、`fd7a:115c:a1e0::/48`）；不是时为 `None`。
    pub fn tailscale_address(text: &str) -> Option<IpAddr> {
        let ip: IpAddr = text.trim().parse().ok()?;
        let assigned = match ip {
            IpAddr::V4(ip) => matches!(ip.octets(), [100, 64..=127, ..]),
            IpAddr::V6(ip) => matches!(ip.segments(), [0xfd7a, 0x115c, 0xa1e0, ..]),
        };
        assigned.then_some(ip)
    }
}

/// 程序路径的 [`Field`]：键名和 [`AgentConfig`] 中对应的字段。
macro_rules! path_field {
    ($key:literal, $field:ident) => {
        Field {
            key: $key,
            hint: Hint::String,
            read: |config, value, name, problems| {
                config.agent.$field = read_string(value, name, problems)
            },
            write: |config| config.agent.$field.clone().map(Json::String),
        }
    };
}

/// `agent` 一节。
pub(super) const AGENT: &[Field] = &[
    Field {
        key: "enabled",
        hint: Hint::Bool,
        read: |config, value, name, problems| {
            config.agent_enabled = read_bool(value, name, problems)
        },
        write: |config| config.agent_enabled.map(Json::Bool),
    },
    Field {
        key: "isolate",
        hint: Hint::Bool,
        read: |config, value, name, problems| {
            config.agent.isolate = read_bool(value, name, problems)
        },
        write: |config| config.agent.isolate.map(Json::Bool),
    },
    Field {
        key: "prewarm",
        hint: Hint::Bool,
        read: |config, value, name, problems| {
            config.agent.prewarm = read_bool(value, name, problems)
        },
        write: |config| config.agent.prewarm.map(Json::Bool),
    },
    Field {
        key: "autoArchiveDays",
        hint: Hint::Number,
        read: |config, value, name, problems| {
            config.agent.archive_days = read_number(
                value,
                name,
                0.0..=365.0,
                t!("settings-agent-archive"),
                problems,
            )
            .map(|n| n.round() as u16);
        },
        write: |config| config.agent.archive_days.map(|n| Json::Number(n.into())),
    },
    Field {
        key: "keepImageDays",
        hint: Hint::Number,
        read: |config, value, name, problems| {
            let label = t!("settings-agent-images");
            config.agent.image_days =
                read_number(value, name, 0.0..=3650.0, label, problems).map(|n| n.round() as u16);
        },
        write: |config| config.agent.image_days.map(|n| Json::Number(n.into())),
    },
    Field {
        key: "promptSuggestions",
        hint: Hint::Bool,
        read: |config, value, name, problems| {
            config.agent.suggestions = read_bool(value, name, problems)
        },
        write: |config| config.agent.suggestions.map(Json::Bool),
    },
    Field {
        key: "predictWithClaude",
        hint: Hint::Bool,
        read: |config, value, name, problems| {
            config.agent.predict = read_bool(value, name, problems)
        },
        write: |config| config.agent.predict.map(Json::Bool),
    },
    Field {
        key: "stayInTray",
        hint: Hint::Bool,
        read: |config, value, name, problems| config.agent.tray = read_bool(value, name, problems),
        write: |config| config.agent.tray.map(Json::Bool),
    },
    Field {
        key: "phoneRemote",
        hint: Hint::Bool,
        read: |config, value, name, problems| config.agent.phone = read_bool(value, name, problems),
        write: |config| config.agent.phone.map(Json::Bool),
    },
    Field {
        key: "phonePort",
        hint: Hint::Number,
        read: |config, value, name, problems| {
            config.agent.phone_port = read_number(
                value,
                name,
                AgentConfig::PHONE_PORT_RANGE,
                t!("settings-agent-phone-port"),
                problems,
            )
            .map(|n| n.round() as u16);
        },
        write: |config| config.agent.phone_port.map(|n| Json::Number(n.into())),
    },
    Field {
        key: "phoneTailscaleAddress",
        hint: Hint::String,
        read: |config, value, name, problems| {
            let text = read_string(value, name, problems);
            config.agent.phone_tailscale = text.filter(|text| {
                let valid = AgentConfig::tailscale_address(text).is_some();
                if !valid {
                    problems.push(t!("config-agent-tailscale-invalid", name = name));
                }
                valid
            });
        },
        write: |config| config.agent.phone_tailscale.clone().map(Json::String),
    },
    Field {
        key: "transferFolder",
        hint: Hint::String,
        read: |config, value, name, problems| {
            config.agent.transfer_folder = read_string(value, name, problems);
        },
        write: |config| config.agent.transfer_folder.clone().map(Json::String),
    },
    path_field!("claudePath", claude_path),
    path_field!("codexPath", codex_path),
    path_field!("antigravityPath", antigravity_path),
];

#[cfg(test)]
mod tests;
