use std::sync::Arc;

use alula_agent::chat::{Input, RateLimit};

use super::super::handoff::{MoreAction, PendingCarry};
use super::super::{ChatHit, MenuKind};
use super::*;
use crate::app::App;
use crate::app::agent::chat::saved;
use crate::app::agent::hub::tests::opened;
use crate::app::snapshot::shoot_if_asked;
use crate::winc::{Winc, WindowKey};

const SUMMARY: &str = "## 目标\n修复登录超时，超时时间改成 30 秒。\n\n## 已完成\n- `src/login.rs`：超时从 5 秒改成 30 秒\n- 加了重试，最多 3 次\n\n## 改过的文件\n- src/login.rs\n- src/retry.rs\n\n## 没做完\n- 还没有跑集成测试\n\n## 注意事项\n- 用户要求不要动 `src/session.rs`";

/// 一段闲着的 `from` 会话，正在写摘要，准备换到 `to`。
fn summing(dir: &std::path::Path, from: Backend, to: Backend) -> (Winc, WindowKey, PendingCarry) {
    let mut winc = Winc::new(None, None);
    let key = winc.add_detached(opened(dir));
    saved::use_file_for_test(Some(dir.join("chat.json")));
    let app = winc.app(key);
    app.sync_agent_folder();
    app.load_agent_saved();
    let chat = &mut app.agent.chat;
    chat.backend = from;
    chat.session = Some("source".into());
    chat.dir = dir.to_path_buf();
    chat.push_for_test(EntryKind::User, "修复登录超时");
    chat.push_for_test(EntryKind::Agent, "超时改成了 30 秒，还没有跑集成测试。");
    let pending = PendingCarry::new(chat, dir, "source", to);
    chat.carrying = Some(pending.clone());
    chat.summing = Some(Arc::new(()));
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
fn antigravity_and_a_spent_quota_leave_the_summary_to_the_target() {
    let mut chat = Session {
        backend: Backend::Antigravity,
        ..Session::default()
    };
    assert_eq!(chat.summary_writer(Backend::Codex), Backend::Codex);
    chat.backend = Backend::Claude;
    assert_eq!(chat.summary_writer(Backend::Codex), Backend::Claude);
    let limit = |resets| RateLimit {
        window: "five_hour".into(),
        used: Some(1.0),
        resets: Some(resets),
        rejected: true,
    };
    chat.limit_reached(&limit(saved::now() + 600));
    assert_eq!(chat.summary_writer(Backend::Codex), Backend::Codex);
    // 已经重置了。
    chat.limit_reached(&limit(saved::now() - 1));
    assert_eq!(chat.summary_writer(Backend::Codex), Backend::Claude);
}

#[test]
fn only_an_agent_that_cannot_stay_read_only_is_replaced() {
    let writers = [(Backend::Codex, 0), (Backend::Claude, 1)];
    let ask = |first: fn() -> AskError| {
        write_summary(&writers, move |n| match n {
            0 => Err(first()),
            _ => Ok("好".into()),
        })
    };
    let text = "好".to_owned();
    let by = Backend::Claude;
    assert_eq!(ask(|| AskError::NotReadOnly), Ok(Written { by, text }));
    assert_eq!(ask(|| AskError::Cancelled), Err(None));
    let spent = ask(|| AskError::Failed("额度用完".into()));
    assert_eq!(spent, Err(Some("额度用完".into())));
    // 没有别的可换：说清楚为什么。
    let none = write_summary(&writers[..1], |_| Err(AskError::NotReadOnly));
    assert!(none.unwrap_err().unwrap().contains("Codex"));
}

#[test]
fn a_summary_opens_a_new_session_and_parks_the_original_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let (mut winc, key, pending) = summing(dir.path(), Backend::Claude, Backend::Codex);
    let app = winc.app(key);
    let source = app.agent.chat.id;
    app.agent.view.input.set_text("没发出去的草稿");
    let settings = &mut app.agent.chat.settings;
    settings.entry(Backend::Claude).or_default().mode = Some("default".into());
    settings.entry(Backend::Codex).or_default().mode = Some("full-access".into());
    app.agent_carry_summary(Some(key), pending, written(Backend::Claude));

    let chat = &app.agent.chat;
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
    assert!(texts(chat)[0].contains("Codex"));

    // 发出去的第一个问题以摘要开头，用户写的在后面；斜杠命令仍在开头。
    let sent = app.agent_attachments_to_send();
    let (message, _) = super::super::attach::compose(app, "接着跑测试", &sent, Vec::new());
    assert!(message.contains(SUMMARY) && message.ends_with("接着跑测试"));
    assert!(message.find(SUMMARY) < message.find("接着跑测试"));
    let (command, _) = super::super::attach::compose(app, "/review", &sent, Vec::new());
    assert!(command.starts_with("/review") && command.contains(SUMMARY));

    // 换回原会话：对话、草稿都在。
    assert!(app.show_agent_task(source));
    assert_eq!(app.agent.chat.entries.len(), 2);
    assert_eq!(app.agent.view.input.text(), "没发出去的草稿");
    untouched(&app.agent.chat);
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
        let id = app.agent.chat.id;
        let watch = Arc::downgrade(app.agent.chat.summing.as_ref().unwrap());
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
                let next = app.agent.chat.fresh();
                app.show_agent_session(next);
                // 赶在停下以前写好的也不用。
                (
                    written(Backend::Claude),
                    cancelled(t!("agent-chat-carry-stale-session")),
                )
            }
            "asked" => {
                app.agent.chat.flow.begin_turn();
                app.agent.chat.flow.stop();
                (
                    written(Backend::Claude),
                    failed(t!("agent-chat-carry-stale-asked")),
                )
            }
            "folder" => {
                app.agent.chat.dir = dir.path().join("elsewhere");
                (
                    written(Backend::Claude),
                    failed(t!("agent-chat-carry-stale-folder")),
                )
            }
            _ => {
                app.agent.chat.reset_conversation();
                app.agent.chat.session = Some("source".into());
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
            assert!(app.agent.chat.entries.is_empty());
            assert!(app.show_agent_task(id));
        }
        let chat = &app.agent.chat;
        assert_eq!((chat.id, chat.backend), (id, Backend::Claude), "{case}");
        assert_eq!(texts(chat)[2..], [reason], "{case}");
        untouched(chat);
        assert!(app.agent.view.attachments.is_empty());
        saved::use_file_for_test(None);
    }
}

#[test]
fn asking_again_stops_the_summary() {
    let dir = tempfile::tempdir().unwrap();
    let (mut winc, key, _) = summing(dir.path(), Backend::Claude, Backend::Codex);
    let chat = &mut winc.app(key).agent.chat;
    let input = vec![Input::Text("先别换，再看一眼".into())];
    chat.flow.question("先别换，再看一眼".into(), input);
    assert!(chat.send_next(|_, _, _| true));
    assert!(chat.summing.is_none() && chat.carrying.is_none());
    let note = t!(
        "agent-chat-summary-cancelled",
        reason = t!("agent-chat-carry-stale-asked")
    );
    assert!(texts(chat).contains(&note.as_str()));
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
        app.agent.chat.carrying = None;
        app.agent.chat.summing = None;
        shoot_if_asked(app, &name("idle"));
        app.press_agent_chat(ChatHit::Menu(MenuKind::More));
        let row = (app.agent.chat.more_rows().iter())
            .position(|a| *a == MoreAction::CarryMenu)
            .unwrap();
        shoot_if_asked(app, &name("menu"));
        app.press_agent_chat(ChatHit::Pick(row));
        let at = (app.agent.chat.carry_actions().iter())
            .position(|a| *a == MoreAction::CarrySummary(Backend::Claude))
            .unwrap();
        assert_eq!(
            app.agent.chat.carry_actions()[at - 1],
            MoreAction::Carry(Backend::Claude)
        );
        shoot_if_asked(app, &name("submenu"));
        assert!(hit(app, ChatHit::SubPick(at)));
        app.agent.view.menu = None;

        app.agent.chat.carrying = Some(pending.clone());
        app.agent.chat.agent_mode = Some("default".into());
        app.agent.chat.options.current.mode = Some("default".into());
        let claude = app.agent.chat.settings.entry(Backend::Claude).or_default();
        claude.mode = Some("bypassPermissions".into());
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
    untouched(&app.agent.chat);
    saved::use_file_for_test(None);
}
