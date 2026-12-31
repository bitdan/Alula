//! 右侧辅助栏的「Agent」聊天：Claude Code 和 Codex 用同一个界面（协议见 `alula_agent::chat`）。
//!
//! 这里是界面的状态和动作，绘制在 `crate::view::agent_chat`：
//!
//! - 顶上一行切换 Agent（换了就开新的对话）、新对话、在编辑器中打开整段对话、停止回答；
//! - 中间是对话，回答边到边追加；滚到最底下时跟着新内容走；
//! - 审批卡片（运行命令、改文件、用别的工具）在输入框上面，点「允许」或「拒绝」；
//! - 底下是多行输入框：`Enter` 发送，`Shift+Enter` 换行。编辑区的当前标签有选中的代码时随问题一起
//!   发出（输入框上方写着带了哪一段），当前标签是图片时附上图片。
//!
//! 打开面板时预先启动 Agent。续上沿用原编号，分叉另取编号，见 fork。

//!
//! 会话本身和它的规则在 `alula_host::chat`。这里按同样的名字再导出它们，各模块的界面部分在
//! 同名目录的 `ui.rs` 里，只服务于面板的模块各是一个文件。

mod add;
pub(crate) mod aside;
mod attach;
pub(crate) mod find;
pub(crate) mod fingerprint;
pub(crate) mod fold;
mod mention;
mod menu_keys;
pub(crate) mod message;
mod panel;
mod paste;
pub(crate) mod pictures;
pub(crate) mod refs;
mod select;
mod suggestion;
mod tips;
mod ui;
pub(crate) mod viewer;

#[cfg(test)]
mod look_tests;
#[cfg(test)]
mod open_tests;

#[cfg(test)]
mod activity {
    mod tests;
}

#[cfg(test)]
mod no_plan {
    mod tests;
}

mod acp {
    pub(crate) use alula_host::chat::acp::*;

    mod ui;
    pub(crate) use ui::SessionMenus;

    #[cfg(test)]
    mod tests;
}

pub(crate) mod background {
    mod ui;
    pub(crate) use ui::{BackgroundHit, BackgroundView};

    #[cfg(test)]
    mod tests;
}

mod context {
    mod ui;
    pub(crate) use ui::Panel;

    #[cfg(test)]
    mod tests;
}

pub(crate) mod fault {
    pub(crate) use alula_host::chat::fault::*;

    mod ui;
    pub(crate) use ui::FaultButtons;

    #[cfg(test)]
    mod tests;
}

mod flow {
    mod ui;

    #[cfg(test)]
    mod tests;
}

mod footer {
    mod ui;

    #[cfg(test)]
    mod tests;
}

pub(crate) mod fork {
    pub(crate) use alula_host::chat::fork::*;

    mod ui;

    #[cfg(test)]
    mod restart;
    #[cfg(test)]
    mod tests;
}

pub(crate) mod handoff {
    pub(crate) use alula_host::chat::handoff::*;

    mod ui;

    #[cfg(test)]
    #[path = "tests.rs"]
    pub(super) mod carry_tests;
}

pub(crate) mod lead {
    pub(crate) use alula_host::chat::lead::*;

    mod cards {
        pub(crate) use alula_host::chat::lead::cards::*;

        mod ui;
        pub(crate) use ui::lead_badge;
    }

    mod integrate {
        pub(crate) use alula_host::chat::lead::integrate::*;

        mod ui;
        pub(crate) use ui::{InWindow, integration_menu};
    }

    mod place {
        mod ui;
    }

    pub(crate) use cards::lead_badge;
    pub(crate) use integrate::{InWindow, integration_menu};

    mod ui;

    #[cfg(test)]
    mod live;
    #[cfg(test)]
    mod tests;
}

mod options {
    pub(crate) use alula_host::chat::options::*;

    mod ui;
    pub(crate) use ui::{ChatMenu, MenuKind};
}

pub(crate) mod pass {
    pub(crate) use alula_host::chat::pass::*;

    mod ui;

    #[cfg(test)]
    mod tests;
}

mod plan {
    mod ui;

    #[cfg(test)]
    mod tests;
}

mod question {
    pub(crate) use alula_host::chat::question::*;

    mod ui;

    #[cfg(test)]
    mod tests;
}

pub(crate) mod records {
    pub(crate) use alula_host::chat::records::*;

    mod ui;
    pub use ui::SessionCommand;
    pub(crate) use ui::open_in;
}

pub(crate) mod remote {
    pub(crate) use alula_host::chat::remote::*;

    mod ui;

    #[cfg(test)]
    mod tests;
}

mod resume {
    mod ui;

    #[cfg(test)]
    mod tests;
}

pub(crate) mod rewind {
    pub(crate) use alula_host::chat::rewind::*;

    mod ui;

    #[cfg(test)]
    mod tests;
}

pub(crate) mod saved {
    pub(crate) use alula_host::chat::saved::*;

    mod ui;
}

mod status {
    mod subagents;
    pub(crate) use alula_host::chat::status::*;
    pub(crate) use subagents::Subagents;

    mod ui;

    #[cfg(test)]
    mod tests;
}

pub(crate) mod summary {
    pub(crate) use alula_host::chat::summary::*;

    mod ui;

    #[cfg(test)]
    mod tests;
}

mod switch {
    mod ui;

    #[cfg(test)]
    mod tests;
}

mod tools {
    pub(crate) use alula_host::chat::tools::*;

    pub(crate) mod commands {
        pub(crate) use alula_host::chat::tools::commands::*;

        mod ui;
    }

    mod ui;

    #[cfg(test)]
    mod discard_tests;
}

pub(crate) use acp::SessionMenus;
pub(crate) use add::attach_title;
pub(crate) use alula_host::chat::*;
pub(crate) use mention::MENTION_ROWS;
pub(crate) use options::{ChatMenu, MenuKind};
pub(crate) use panel::{ChatView, DelegationScroll};
pub(crate) use select::{ChatPoint, ChatRun, chars_in};
pub(crate) use tips::has_tip;
pub(crate) use ui::ChatHit;
