//! Agent 的核心：会话、排队、审批、记录、任务和指挥，没有界面。
//!
//! 界面和手机都是控制端：给会话做的事见 [`chat`]，停放着的会话和它们的汇总见 [`hub`]、[`tasks`]。
//! 核心不建主循环，由外壳推着走，入口见 [`host`]；有事件时用 [`Waker`] 叫醒外壳的主线程，要告诉
//! 用户的话交给外壳显示。桌面的外壳是 `winc-app` 的 `winc/agents`。
//!
//! 本 crate 不依赖窗口、布局和绘制，由 `xtask` 的 `LAYERS` 检查。

// 测试只访问本机。
#![cfg_attr(test, allow(clippy::disallowed_methods))]
// 测试一项一项地摆好会话的状态，写成结构体字面量反而难读。
#![cfg_attr(test, allow(clippy::field_reassign_with_default))]

pub mod chat;
pub mod data;
pub mod fingerprint;
pub mod host;
pub mod hub;
pub mod inside;
pub mod issues;
pub mod media;
pub mod oneshot;
pub mod phone;
pub mod pulls;
pub mod quota;
pub mod review;
pub mod schedule;
mod settings;
pub mod sync;
pub mod tasks;
#[cfg(test)]
mod testing;
pub mod tools;
pub mod wake;

pub use alula_agent::chat::Backend;
pub use chat::acp::login_command;
pub use data::use_user_data;
pub use settings::{AgentSettings, agent_command, program};
pub use tools::Tools;
pub use wake::{Wake, Waker};
