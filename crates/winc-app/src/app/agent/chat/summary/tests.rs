use super::super::handoff::{MoreAction, PendingCarry};
use super::super::{ChatHit, MenuKind};
use super::*;
use crate::app::App;
use crate::app::agent::chat::saved;
use crate::app::agent::chat::{EntryKind, Session};
use crate::app::agent::hub::tests::opened;
use crate::app::snapshot::shoot_if_asked;
use crate::winc::{Winc, WindowKey};
use alula_agent::chat::Backend;
use alula_agent::chat::Input;
use std::sync::Arc;
use winc_i18n::t;

const SUMMARY: &str = "## 目标\n修复登录超时，超时时间改成 30 秒。\n\n## 已完成\n- `src/login.rs`：超时从 5 秒改成 30 秒\n- 加了重试，最多 3 次\n\n## 改过的文件\n- src/login.rs\n- src/retry.rs\n\n## 没做完\n- 还没有跑集成测试\n\n## 注意事项\n- 用户要求不要动 `src/session.rs`";

/// 一段闲着的 `from` 会话，正在写摘要，准备换到 `to`。
fn summing(dir: &std::path::Path, from: Backend, to: Backend) -> (Winc, WindowKey, PendingCarry) {
    let mut winc = Winc::new(None, None);
    let key = winc.add_detached(opened(dir));
    saved::use_file_for_test(Some(dir.join("chat.json")));
    let app = winc.app(key);
    app.sync_agent_folder();
    app.load_agent_saved();
    let mut chat = app.agent.chat.get_mut();
    chat.backend = from;
    chat.session = Some("source".into());
    chat.dir = dir.to_path_buf();
    chat.push_for_test(EntryKind::User, "修复登录超时");
    chat.push_for_test(EntryKind::Agent, "超时改成了 30 秒，还没有跑集成测试。");
    let pending = PendingCarry::new(&chat, dir, "source", to);
    chat.carrying = Some(pending.clone());
    chat.summing = Some(Arc::new(()));
    drop(chat);
    (winc, key, pending)
}

fn written(by: Backend) -> Result<Written, Option<String>> {
    Ok(Written {
        by,
        text: SUMMARY.into(),
    })
}

fn texts(chat: &Session) -> Vec<&str> {
    chat.entries.iter().map(|e| e.text.as_str()).collect()
}

/// 原会话还是原来那样，能接着用、能再换。
fn untouched(chat: &Session) {
    assert_eq!(chat.session.as_deref(), Some("source"));
    assert_eq!(texts(chat)[0], "修复登录超时");
    assert!(chat.carrying.is_none() && chat.summing.is_none());
    assert!(chat.summary_progress().is_none());
    assert!(chat.more_actions().contains(&MoreAction::Fork));
}

#[test]
fn a_summary_opens_a_new_session_and_parks_the_original_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let (mut winc, key, pending) = summing(dir.path(), Backend::Claude, Backend::Codex);
    let app = winc.app(key);
    let source = app.agent.chat.get().id;
    app.agent.view.input.set_text("没发出去的草稿");
    let mut chat = app.agent.chat.get_mut();
    let settings = &mut chat.settings;
    settings.entry(Backend::Claude).or_default().mode = Some("default".into());
    settings.entry(Backend::Codex).or_default().mode = Some("full-access".into());
    drop(chat);
    app.agent_carry_summary(Some(key), pending, written(Backend::Claude));

    let chat = app.agent.chat.get();
    assert_ne!(chat.id, source);
    assert_eq!(chat.backend, Backend::Codex);
    assert_eq!(chat.title().as_deref(), Some("修复登录超时"));
    assert_eq!(chat.mode().as_deref(), Some("read-only"), "权限不放宽");
    assert_eq!(
        chat.settings[&Backend::Codex].mode.as_deref(),
        Some("full-access")
    );
    let tool = chat.entries.last().unwrap().tool.as_deref().unwrap();
    assert!(tool.open && tool.detail == SUMMARY);
    assert!(texts(&chat)[0].contains("Codex"));
    drop(chat);

    // 发出去的第一个问题以摘要开头，用户写的在后面；斜杠命令仍在开头。
    let sent = app.agent_attachments_to_send();
    let (message, _) = super::super::attach::compose(app, "接着跑测试", &sent, Vec::new());
    assert!(message.contains(SUMMARY) && message.ends_with("接着跑测试"));
    assert!(message.find(SUMMARY) < message.find("接着跑测试"));
    let (command, _) = super::super::attach::compose(app, "/review", &sent, Vec::new());
    assert!(command.starts_with("/review") && command.contains(SUMMARY));

    // 换回原会话：对话、草稿都在。
    assert!(app.show_agent_task(source));
    assert_eq!(app.agent.chat.get().entries.len(), 2);
    assert_eq!(app.agent.view.input.text(), "没发出去的草稿");
    untouched(&app.agent.chat.get());
    saved::use_file_for_test(None);
}

#[test]
fn the_summary_can_be_edited_before_it_is_sent() {
    let dir = tempfile::tempdir().unwrap();
    let (mut winc, key, pending) = summing(dir.path(), Backend::Antigravity, Backend::Claude);
    let app = winc.app(key);
    app.agent_carry_summary(Some(key), pending, written(Backend::Claude));
    app.agent.view.input.set_text("接着做");
    app.press_agent_chat(ChatHit::EditAttachment(0));
    assert!(app.agent.view.attachments.is_empty());
    let text = app.agent.view.input.text().to_owned();
    assert!(text.contains(SUMMARY) && text.ends_with("接着做"));
    assert!(text.contains("Antigravity"), "说明这份摘要从哪来");
    saved::use_file_for_test(None);
}

#[test]
fn failing_cancelling_or_leaving_keeps_the_original_and_says_why() {
    for case in ["failed", "cancelled", "left", "asked", "folder", "agent"] {
        let dir = tempfile::tempdir().unwrap();
        let (mut winc, key, pending) = summing(dir.path(), Backend::Claude, Backend::Codex);
        let app = winc.app(key);
        let id = app.agent.chat.get().id;
        let watch = Arc::downgrade(app.agent.chat.get().summing.as_ref().unwrap());
        let cancelled = |reason: &str| t!("agent-chat-summary-cancelled", reason = reason);
        let failed = |error: &str| {
            t!(
                "agent-chat-summary-failed",
                error = error,
                to = Backend::Codex.name()
            )
        };
        let (result, reason) = match case {
            "failed" => (
                Err(Some("You've hit your limit".to_owned())),
                failed("You've hit your limit"),
            ),
            "cancelled" => {
                app.press_agent_chat(ChatHit::CancelSummary);
                (
                    Err(None),
                    cancelled(t!("agent-chat-summary-cancelled-reason")),
                )
            }
            "left" => {
                let next = app.agent.chat.get().fresh();
                app.show_agent_session(next);
                // 赶在停下以前写好的也不用。
                (
                    written(Backend::Claude),
                    cancelled(t!("agent-chat-carry-stale-session")),
                )
            }
            "asked" => {
                app.agent.chat.get_mut().flow.begin_turn();
                app.agent.chat.get_mut().flow.stop();
                (
                    written(Backend::Claude),
                    failed(t!("agent-chat-carry-stale-asked")),
                )
            }
            "folder" => {
                app.agent.chat.get_mut().dir = dir.path().join("elsewhere");
                (
                    written(Backend::Claude),
                    failed(t!("agent-chat-carry-stale-folder")),
                )
            }
            _ => {
                app.agent.chat.get_mut().reset_conversation();
                app.agent.chat.get_mut().session = Some("source".into());
                (
                    written(Backend::Claude),
                    cancelled(t!("agent-chat-carry-stale-session")),
                )
            }
        };
        if matches!(case, "cancelled" | "left" | "agent") {
            assert_eq!(watch.strong_count(), 0, "{case}：后台要停下");
        }
        app.agent_carry_summary(Some(key), pending, result);
        if case == "left" {
            assert!(app.agent.chat.get().entries.is_empty());
            assert!(app.show_agent_task(id));
        }
        let chat = app.agent.chat.get();
        assert_eq!((chat.id, chat.backend), (id, Backend::Claude), "{case}");
        assert_eq!(texts(&chat)[2..], [reason], "{case}");
        untouched(&chat);
        assert!(app.agent.view.attachments.is_empty());
        saved::use_file_for_test(None);
    }
}

#[test]
fn asking_again_stops_the_summary() {
    let dir = tempfile::tempdir().unwrap();
    let (mut winc, key, _) = summing(dir.path(), Backend::Claude, Backend::Codex);
    let mut chat = winc.app(key).agent.chat.get_mut();
    let input = vec![Input::Text("先别换，再看一眼".into())];
    chat.flow.question("先别换，再看一眼".into(), input);
    assert!(chat.send_next(|_, _, _| true));
    assert!(chat.summing.is_none() && chat.carrying.is_none());
    let note = t!(
        "agent-chat-summary-cancelled",
        reason = t!("agent-chat-carry-stale-asked")
    );
    assert!(texts(&chat).contains(&note.as_str()));
    saved::use_file_for_test(None);
}

#[test]
fn the_menu_and_the_panel_show_every_step() {
    for narrow in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (mut winc, key, pending) = summing(dir.path(), Backend::Antigravity, Backend::Claude);
        let app = winc.app(key);
        app.config.agent_enabled = Some(true);
        app.show_agent_chat_tab();
        if narrow {
            app.terminal.width = 280.0;
        }
        let name = |step: &str| {
            format!(
                "agent-summary-{step}{}",
                if narrow { "-narrow" } else { "" }
            )
        };
        let hit = |app: &App, hit| app.agent.view.hits.iter().any(|(_, h)| *h == hit);
        shoot_if_asked(app, &name("running"));
        assert!(hit(app, ChatHit::CancelSummary));

        // 菜单：两种换法挨着。
        app.agent.chat.get_mut().carrying = None;
        app.agent.chat.get_mut().summing = None;
        shoot_if_asked(app, &name("idle"));
        app.press_agent_chat(ChatHit::Menu(MenuKind::More));
        let row = (app.agent.chat.get().more_rows().iter())
            .position(|a| *a == MoreAction::CarryMenu)
            .unwrap();
        shoot_if_asked(app, &name("menu"));
        app.press_agent_chat(ChatHit::Pick(row));
        let at = (app.agent.chat.get().carry_actions().iter())
            .position(|a| *a == MoreAction::CarrySummary(Backend::Claude))
            .unwrap();
        assert_eq!(
            app.agent.chat.get().carry_actions()[at - 1],
            MoreAction::Carry(Backend::Claude)
        );
        shoot_if_asked(app, &name("submenu"));
        assert!(hit(app, ChatHit::SubPick(at)));
        app.agent.view.menu = None;

        app.agent.chat.get_mut().carrying = Some(pending.clone());
        app.agent.chat.get_mut().agent_mode = Some("default".into());
        app.agent.chat.get_mut().options.current.mode = Some("default".into());
        let mut chat = app.agent.chat.get_mut();
        let claude = chat.settings.entry(Backend::Claude).or_default();
        claude.mode = Some("bypassPermissions".into());
        drop(chat);
        app.agent_carry_summary(Some(key), pending, written(Backend::Claude));
        shoot_if_asked(app, &name("ready"));
        assert!(hit(app, ChatHit::EditAttachment(0)) && hit(app, ChatHit::Detach(0)));
        assert!(app.agent_chat_tip(ChatHit::EditAttachment(0)).is_some());
        saved::use_file_for_test(None);
    }
}

#[test]
fn a_failure_is_shown_in_the_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let (mut winc, key, pending) = summing(dir.path(), Backend::Claude, Backend::Codex);
    let app = winc.app(key);
    app.config.agent_enabled = Some(true);
    app.show_agent_chat_tab();
    let error = Some("You've hit your session limit · resets 3pm".to_owned());
    app.agent_carry_summary(Some(key), pending, Err(error));
    shoot_if_asked(app, "agent-summary-failed");
    untouched(&app.agent.chat.get());
    saved::use_file_for_test(None);
}
