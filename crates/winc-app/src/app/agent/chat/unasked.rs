//! 什么都不问就动手的权限（全自动）：哪些模式算，设备开的怎么收回来。

use alula_agent::chat::{Access, Backend};

use super::Session;

/// 模式 `mode` 是不是全自动：什么都不问用户。不认识的按是算。
///
/// 按各家实际的行为定，不按名字：Codex 的 `auto` 有沙箱，越界时还会问；Claude 的 `auto` 由分类器代替
/// 用户审批，用户一次也不会被问到。
pub(super) fn is_full_auto(backend: Backend, mode: &str) -> bool {
    (backend, mode) == (Backend::Claude, "auto")
        || (backend.access(mode)).is_none_or(|access| access == Access::Full)
}

/// 从全自动切回哪个模式：平时用的，它也是全自动时用问用户的那个。`config_asks` 说知道 Agent 自己的配置
/// 不是全自动。
pub(super) fn safe_mode(
    backend: Backend,
    usual: Option<String>,
    config_asks: bool,
) -> Option<String> {
    match (backend, usual) {
        // 权限只在一次连接里有效，没有「平时用的」。
        (Backend::Antigravity, _) => Some("default".to_owned()),
        (backend, Some(mode)) if !is_full_auto(backend, &mode) => Some(mode),
        (Backend::Codex, None) if config_asks => None,
        (Backend::Codex, _) => Some("auto".to_owned()),
        (Backend::Claude, _) => Some("default".to_owned()),
    }
}

impl Session {
    /// 现在是全自动；不知道时也算，例如 Agent 还没启动、没说过现在的模式。
    pub(super) fn runs_unasked(&self) -> bool {
        match self.mode() {
            Some(mode) => is_full_auto(self.backend, &mode),
            None => self.config_unasked(),
        }
    }

    /// 按 Agent 自己的配置是全自动，或者不知道。
    pub(super) fn config_unasked(&self) -> bool {
        (self.configured).is_none_or(|access| access == Access::Full)
    }

    /// 哪台设备把它切到了全自动；已经不是全自动时为 `None`。
    pub(crate) fn raiser(&self) -> Option<&str> {
        self.raised_by.as_deref().filter(|_| self.runs_unasked())
    }
}
