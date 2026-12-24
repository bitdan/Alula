//! 换 Agent 继续的异步一半：后台读完 Antigravity 的对话后，只有会话没被动过才写文件、才切。
#![allow(
    clippy::disallowed_methods,
    reason = "只访问本机：测试把会话目录指到临时目录里"
)]

use super::*;

#[test]
fn a_disconnected_full_auto_no_longer_counts_as_full_auto() {
    let mut chat = Session {
        backend: Backend::Antigravity,
        agent_mode: Some("bypassPermissions".into()),
        ..Session::default()
    };
    assert_eq!(chat.access(), Some(Access::Edits));
    chat.agent_mode = None;
    assert_eq!(chat.access(), None);
}

#[test]
fn codex_from_config_counts_as_wide_as_it_reported() {
    let mut chat = Session {
        backend: Backend::Codex,
        ..Session::default()
    };
    assert_eq!(chat.access(), None);
    chat.apply(alula_agent::chat::Event::ConfiguredAccess(
        Access::Workspace,
    ));
    assert_eq!(chat.access(), Some(Access::Workspace));
    chat.settings.entry(Backend::Codex).or_default().mode = Some("read-only".into());
    assert_eq!(chat.access(), Some(Access::Ask));
}
