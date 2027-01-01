//! 「会话」总览：各窗口和停放着的 Agent 会话、终端里报告状态的 Agent。侧栏的「聊天」视图把它们和
//! 聊过的会话按项目列在一起（各行见 [`list`]，绘制在 `crate::view::agent_tasks`）。
//!
//! 一个窗口看不到别的窗口，所以由 `crate::winc` 在每个事件处理完后把各处的会话汇总成
//! [`Overview`] 放进 [`AgentHub`]；窗口里点了什么（打开某段会话、答复审批、跳到终端）也先记在
//! Hub 上，由它交给会话现在的主人去做（见 `crate::winc::agents`）。
//!
//! 会话在获得焦点的窗口里显示过，就算看过：「出错」「已完成」回到「空闲」。

//!
//! 汇总和规则在 `alula_host::tasks`，这里是窗口的一侧。

mod menu;
mod pulls;
mod ui;
mod workspace;

mod archive {
    mod ui;

    #[cfg(test)]
    mod tests;
}

mod delete {
    pub(crate) use alula_host::tasks::delete::*;

    mod ui;

    #[cfg(test)]
    mod tests;
}

pub(crate) mod list {
    mod sidebar;
    pub(crate) use alula_host::tasks::list::*;

    mod ui;

    #[cfg(test)]
    mod tests;
}

mod new {
    pub(crate) use alula_host::tasks::new::*;

    mod ui;
}

#[cfg(test)]
mod new_by_phone {
    pub(crate) use alula_host::tasks::new_by_phone::*;

    mod ui;

    #[allow(
        clippy::field_reassign_with_default,
        reason = "一项一项地摆好会话的状态"
    )]
    mod tests;
}

mod remove {
    pub(crate) use alula_host::tasks::remove::*;

    mod ui;
    pub(crate) use ui::{Removal, removal_warnings};

    #[cfg(test)]
    mod tests;
}

mod setup {
    pub(crate) use alula_host::tasks::setup::*;

    mod ui;
    pub(crate) use ui::SetupAnswer;
}

pub(crate) use alula_host::tasks::*;
pub(crate) use menu::COMPARE_WAIT;
pub use menu::TaskCommand;
pub(crate) use pulls::PullCard;
pub(in crate::app::agent) use pulls::menu as pull_menu;
pub(crate) use remove::removal_warnings;
pub(crate) use setup::SetupAnswer;
pub(crate) use ui::{TaskHit, TasksView};

#[cfg(test)]
pub(in crate::app::agent) use tests::live_row;

#[cfg(test)]
#[allow(
    clippy::field_reassign_with_default,
    reason = "一项一项地摆好会话的状态"
)]
mod tests;
