//! 审查 Agent 的改动：在差异里选中代码，就地追问（见 [`side`]），或者写意见（见
//! [`comments`]）；看清这一轮改了什么（见 [`turn`]）。
//!
//! 选中的代码记成一段 [`Quote`]（文件、哪一侧、第几行、原文）；紧挨着选区弹出一行输入框
//! （[`ReviewInput`]），`Enter` 提交，焦点回到差异。绘制在 `crate::view::agent_review`。

mod comments;
mod ui;

mod side {
    mod ui;
    pub(crate) use ui::SideLink;
}

pub(crate) mod turn {
    pub(crate) use alula_host::review::turn::*;

    pub(crate) mod commands {
        #[cfg(test)]
        pub(crate) use alula_host::review::turn::commands::*;

        mod ui;

        #[cfg(test)]
        #[allow(
            clippy::field_reassign_with_default,
            reason = "一项一项地摆好会话的状态"
        )]
        mod tests;
    }

    mod ui;
    pub(crate) use ui::TurnMarks;
}

pub(crate) use alula_host::review::*;
pub(crate) use ui::{Purpose, Review, ReviewHit};

// 测试里 `[1..2]` 说的就是只有一处的行区间。
#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests;
