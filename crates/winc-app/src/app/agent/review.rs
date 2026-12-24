//! 审查 Agent 的改动：在差异里选中代码，就地追问（见 [`side`]），或者写意见（见
//! [`comments`]）；看清这一轮改了什么（见 [`turn`]）。
//!
//! 选中的代码记成一段 [`Quote`]（文件、哪一侧、第几行、原文）；紧挨着选区弹出一行输入框
//! （[`ReviewInput`]），`Enter` 提交，焦点回到差异。绘制在 `crate::view::agent_review`。

pub(crate) mod comments;
mod side;
pub(crate) mod turn;
mod ui;

pub(crate) use ui::{Purpose, Review, ReviewHit};

use std::path::PathBuf;

use winc_i18n::t;

/// 差异里的一段代码。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Quote {
    /// 文件的完整路径。
    pub path: PathBuf,
    /// 在改动前的一侧（否则在改动后的一侧）。
    pub old: bool,
    /// 这一侧的标题，例如「HEAD」「工作区」。
    pub side: String,
    /// 首末行，从 1 起。
    pub first: usize,
    pub last: usize,
    /// 选中的原文，最多 [`CONTEXT_LIMIT`] 个字符。
    pub text: String,
}

impl Quote {
    /// `lock.rs:12–30`。
    pub(crate) fn label(&self) -> String {
        let name = winc_editor::display_name(&self.path);
        if self.first == self.last {
            format!("{name}:{}", self.first)
        } else {
            format!("{name}:{}–{}", self.first, self.last)
        }
    }

    /// 哪一侧的说法：「改动前（HEAD）」。
    fn side_text(&self) -> String {
        if self.old {
            t!("agent-review-side-old", title = self.side.as_str())
        } else {
            t!("agent-review-side-new", title = self.side.as_str())
        }
    }
}

// 测试里 `[1..2]` 说的就是只有一处的行区间。
#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests;
