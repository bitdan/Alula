//! 配置文件中 `agent` 一节：各 Agent 的程序路径、会话的归档，以及读写规则。

use super::fields::{read_bool, read_number, read_string};
use super::*;

/// `agent` 一节中模块开关以外的设置；开关见 [`Config::agent_enabled`]。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AgentConfig {
    /// 闲置多少天后归档会话，0 表示从不。
    pub archive_days: Option<u16>,
    /// Agent 面板启动 Claude 用的程序路径；没写时在 `PATH` 里找 `claude`。
    pub claude_path: Option<String>,
    /// Agent 面板启动 Codex 用的程序路径；没写时在 `PATH` 里找 `codex`。
    pub codex_path: Option<String>,
    /// 用户指定的 Antigravity 程序或启动脚本；未设置时在 `PATH` 中查找 `agy`。
    pub antigravity_path: Option<String>,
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
    path_field!("claudePath", claude_path),
    path_field!("codexPath", codex_path),
    path_field!("antigravityPath", antigravity_path),
];

#[cfg(test)]
mod tests;
