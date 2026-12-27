//! 会话在列表里的一行进展（约定第 7 节的 `brief`），和各 Agent 剩下的额度（第 5 节「剩余额度」）。

use crate::limits::{BRIEF_TEXT, QUOTAS};
use crate::write::{Object, clip_line};

/// 一行进展：在等什么、计划做到第几步、出错的原因，或者最后一段回答的开头。是哪一种看会话的状态。
#[derive(Clone, PartialEq, Eq)]
pub struct Brief {
    /// 一行文字，是对话内容。
    pub text: String,
    /// 计划正在做第几步（从 1 起），一共几步。
    pub step: Option<(usize, usize)>,
}

/// 内容是对话，`Debug` 不显示。
impl std::fmt::Debug for Brief {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Brief(..)")
    }
}

impl Brief {
    pub(crate) fn json(&self) -> String {
        Object::new()
            .text("text", &clip_line(&self.text, BRIEF_TEXT))
            .maybe_number("step", self.step.map(|(at, _)| at as u64))
            .maybe_number("steps", self.step.map(|(_, all)| all as u64))
            .done()
    }
}

/// 一家 Agent 的额度。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quota {
    /// `claude` 或 `codex`。
    pub agent: String,
    /// 它的各种额度。
    pub windows: Vec<QuotaWindow>,
}

/// 一种额度，例如 5 小时的。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotaWindow {
    /// 显示的名字，已经是界面语言。
    pub name: String,
    /// 剩下百分之几。
    pub left: u8,
    /// 什么时候恢复，Unix 毫秒；不知道时为 `None`。
    pub resets: Option<u64>,
}

/// `quota.get` 的答复。
pub(crate) fn quotas_json(quotas: &[Quota]) -> String {
    let window = |one: &QuotaWindow| {
        Object::new()
            .text("name", &one.name)
            .number("left", u64::from(one.left.min(100)))
            .maybe_number("resets", one.resets)
            .done()
    };
    let agents = quotas.iter().map(|quota| {
        Object::new()
            .text("agent", &quota.agent)
            .list("windows", quota.windows.iter().take(QUOTAS).map(window))
            .done()
    });
    Object::new().list("agents", agents).done()
}
