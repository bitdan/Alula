//! 换 Agent 继续的异步一半：后台读完 Antigravity 的对话后，只有会话没被动过才写文件、才切。
#![allow(
    clippy::disallowed_methods,
    reason = "只访问本机：测试把会话目录指到临时目录里"
)]

use super::*;
use crate::app::agent::chat::saved;
use crate::app::agent::hub::tests::opened;
use crate::winc::Winc;
use winc_agent::carry::Item;

/// 把 Claude、Codex 的会话目录指到临时目录（测试专用的覆盖，不改环境），不碰用户真实的
/// ~/.claude、~/.codex；释放时恢复。
struct Homes {
    claude: tempfile::TempDir,
    codex: tempfile::TempDir,
}

impl Homes {
    fn new() -> Self {
        let homes = Self {
            claude: tempfile::tempdir().unwrap(),
            codex: tempfile::tempdir().unwrap(),
        };
        winc_agent::carry::use_homes_for_test(
            Some(homes.claude.path().to_path_buf()),
            Some(homes.codex.path().to_path_buf()),
        );
        homes
    }

    /// 临时的 Claude 目录里写出的会话文件数。
    fn written(&self) -> usize {
        std::fs::read_dir(self.claude.path().join("projects"))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .flat_map(|e| std::fs::read_dir(e.path()).into_iter().flatten())
            .filter_map(Result::ok)
            .count()
    }
}

impl Drop for Homes {
    fn drop(&mut self) {
        winc_agent::carry::use_homes_for_test(None, None);
    }
}

/// 一段闲着的 Antigravity 会话，正在后台读，准备换到 Claude。窗口编号来自 `Winc`，
/// 结果只有送回同一个窗口才有效。
fn reading(dir: &std::path::Path) -> (Winc, crate::winc::WindowKey, PendingCarry) {
    let mut winc = Winc::new(None, None);
    let key = winc.add_detached(opened(dir));
    saved::use_file_for_test(Some(dir.join("chat.json")));
    let chat = &mut winc.app(key).agent.chat;
    chat.backend = Backend::Antigravity;
    chat.session = Some("source".into());
    chat.dir = dir.to_path_buf();
    chat.push_for_test(EntryKind::User, "问过了");
    let pending = PendingCarry {
        chat: chat.id,
        dir: dir.to_path_buf(),
        cwd: dir.to_path_buf(),
        source: "source".into(),
        to: Backend::Claude,
        turns: chat.flow.turn(),
    };
    chat.carrying = Some(pending.clone());
    (winc, key, pending)
}

fn items() -> Vec<Item> {
    vec![
        Item::User {
            text: "问过了".into(),
            images: vec![],
        },
        Item::Assistant("答过了".into()),
    ]
}

/// 失败提示用的是既有的「没能换 Agent」文案。
fn failed_shown(app: &App, reason: &str) {
    let text = app.status_text().unwrap_or_default().into_owned();
    let expected = t!("agent-chat-carry-failed", error = reason).to_string();
    assert_eq!(text, expected);
}

#[test]
fn a_finished_read_switches_only_while_the_session_is_untouched() {
    let homes = Homes::new();
    let dir = tempfile::tempdir().unwrap();
    let (mut winc, key, pending) = reading(dir.path());
    winc.app(key)
        .agent_carry_read(Some(key), pending, Ok(items()));
    let chat = &winc.app(key).agent.chat;
    assert_eq!(chat.backend, Backend::Claude);
    assert!(chat.carrying.is_none());
    assert!(chat.session.as_deref().is_some_and(|id| id != "source"));
    assert!(
        chat.entries
            .last()
            .unwrap()
            .text
            .contains("claude --resume")
    );
    assert_eq!(homes.written(), 1, "新文件写在临时的 Claude 目录里");
    saved::use_file_for_test(None);
}

#[test]
fn a_read_that_finishes_after_a_change_writes_nothing_and_says_why() {
    let homes = Homes::new();
    for change in ["session", "question", "folder"] {
        let dir = tempfile::tempdir().unwrap();
        let (mut winc, key, pending) = reading(dir.path());
        let reason = match change {
            "session" => {
                let next = winc.app(key).agent.chat.fresh();
                winc.app(key).show_agent_session(next);
                t!("agent-chat-carry-stale-session")
            }
            "question" => {
                winc.app(key).agent.chat.flow.begin_turn();
                t!("agent-chat-carry-stale-asked")
            }
            _ => {
                winc.app(key).agent.chat.dir = dir.path().join("elsewhere");
                t!("agent-chat-carry-stale-folder")
            }
        };
        winc.app(key)
            .agent_carry_read(Some(key), pending.clone(), Ok(items()));
        // 没切、没写。
        assert!(
            winc.app(key)
                .agent
                .chat
                .session
                .as_deref()
                .is_none_or(|id| id == "source")
        );
        assert_eq!(homes.written(), 0, "{change}");
        failed_shown(winc.app(key), reason);
        saved::use_file_for_test(None);
    }
}

#[test]
fn a_read_that_finishes_after_parking_and_reopening_writes_nothing() {
    let homes = Homes::new();
    let dir = tempfile::tempdir().unwrap();
    let (mut winc, key, pending) = reading(dir.path());
    let chat_id = pending.chat;
    // 停放再取回：读取标记随离开视野作废，菜单里立刻又能切换。
    let next = winc.app(key).agent.chat.fresh();
    winc.app(key).show_agent_session(next);
    assert!(winc.app(key).show_agent_task(chat_id));
    let chat = &winc.app(key).agent.chat;
    assert_eq!(chat.id, chat_id);
    assert!(chat.carrying.is_none(), "标记不能留在取回的会话上");
    assert!(
        chat.more_actions()
            .contains(&MoreAction::Carry(Backend::Claude))
    );
    // 迟到的结果：不写、不切，但要告诉用户。
    winc.app(key)
        .agent_carry_read(Some(key), pending, Ok(items()));
    assert_eq!(winc.app(key).agent.chat.backend, Backend::Antigravity);
    assert_eq!(homes.written(), 0);
    failed_shown(winc.app(key), t!("agent-chat-carry-stale-session"));
    saved::use_file_for_test(None);
}

#[test]
fn a_result_for_another_window_writes_nothing_and_says_why() {
    let homes = Homes::new();
    let dir = tempfile::tempdir().unwrap();
    let (mut winc, key, pending) = reading(dir.path());
    // 另一个窗口收到了这份结果（原窗口关掉时事件会转交）：不写、不切。
    let other = winc.add_detached(opened(dir.path()));
    winc.app(other)
        .agent_carry_read(Some(key), pending.clone(), Ok(items()));
    assert_eq!(homes.written(), 0);
    failed_shown(winc.app(other), t!("agent-chat-carry-stale-session"));
    // 原窗口的标记还在，自己的结果照常生效。
    assert!(winc.app(key).agent.chat.carrying.is_some());
    winc.app(key)
        .agent_carry_read(Some(key), pending, Ok(items()));
    assert_eq!(winc.app(key).agent.chat.backend, Backend::Claude);
    assert_eq!(homes.written(), 1);
    saved::use_file_for_test(None);
}

#[test]
fn a_failed_read_leaves_the_source_usable_and_the_switch_retryable() {
    let homes = Homes::new();
    let dir = tempfile::tempdir().unwrap();
    let (mut winc, key, pending) = reading(dir.path());
    winc.app(key)
        .agent_carry_read(Some(key), pending.clone(), Err("timed out".into()));
    let chat = &winc.app(key).agent.chat;
    assert_eq!(chat.backend, Backend::Antigravity);
    assert_eq!(chat.session.as_deref(), Some("source"));
    assert!(chat.carrying.is_none());
    // 菜单又提供切换。
    assert!(
        chat.more_actions()
            .contains(&MoreAction::Carry(Backend::Claude))
    );
    failed_shown(winc.app(key), "timed out");
    // 再读一次成功。
    let chat = &mut winc.app(key).agent.chat;
    chat.carrying = Some(pending.clone());
    winc.app(key)
        .agent_carry_read(Some(key), pending, Ok(items()));
    assert_eq!(winc.app(key).agent.chat.backend, Backend::Claude);
    assert_eq!(homes.written(), 1);
    saved::use_file_for_test(None);
}
