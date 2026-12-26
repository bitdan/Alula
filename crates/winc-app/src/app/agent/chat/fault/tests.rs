//! 事件里的错误文字取自真实程序的输出（Claude Code 2.1.353、codex-cli 0.179.0、agy 1.6.1，用
//! 临时的空配置连本机的假接口）；各家原始消息怎么变成这些事件，见 `alula_agent::failure` 的测试。

use super::super::{ChatHit, MenuKind};
use super::*;
use crate::app::agent::AgentHover;
use crate::app::agent::chat::Strip;
use crate::app::agent::chat::{EntryKind, Session};
use crate::app::snapshot::{blank_app, shoot_if_asked};
use alula_agent::chat::{Backend, Event};
use alula_agent::failure::Cause;
use winc_i18n::t;

const CLAUDE_LOGIN: &str = "Not logged in · Please run /login";

const CODEX_QUOTA: &str = "Quota exceeded. Check your plan and billing details.";

const AGY_KEY: &str = r#"request failed (code 401): {"error":{"type":"invalid_request_error","code":"invalid_api_key","message":"Incorrect API key provided: sk-abc12345678901234567890.","param":null}}"#;

const CODEX_WAIT: &str = "Reconnecting... waiting for network";

/// 问过一个问题、正在回答的会话。
fn asked(backend: Backend) -> Session {
    let mut chat = Session {
        backend,
        session: Some("s1".into()),
        ..Session::default()
    };
    ask(&mut chat, "改一下登录");
    chat
}

/// 真的走一遍发送：记下最近的问题。
fn ask(chat: &mut Session, text: &str) {
    chat.queue_for_test(text);
    chat.flow.deliver();
    assert!(chat.send_next(|_, _, _| true));
}

fn fail(chat: &mut Session, cause: Option<Cause>, error: &str) {
    if let Some(cause) = cause {
        chat.apply(Event::Cause(cause));
    }
    chat.apply(Event::TurnDone {
        status: "failed".into(),
        error: Some(error.into()),
    });
}

fn done(chat: &mut Session) {
    chat.apply(Event::TurnDone {
        status: "completed".into(),
        error: None,
    });
}

fn buttons(chat: &Session) -> Vec<ChatHit> {
    chat.fault_buttons(chat.fault().unwrap())
}

fn errors(chat: &Session) -> usize {
    (chat.entries.iter())
        .filter(|e| e.kind == EntryKind::Error)
        .count()
}

#[test]
fn each_cause_offers_what_helps_and_works() {
    use FaultHit as F;
    let hit = ChatHit::Fault;
    let carry = |to| hit(F::Carry(to));
    let cases = [
        (
            Backend::Claude,
            Cause::SignIn,
            vec![ChatHit::Login, hit(F::Retry), carry(Backend::Codex)],
        ),
        (
            Backend::Codex,
            Cause::SignIn,
            vec![ChatHit::Login, hit(F::Retry), carry(Backend::Claude)],
        ),
        // 它的对话要启动它才读得出来，没登录时带不走。
        (
            Backend::Antigravity,
            Cause::SignIn,
            vec![ChatHit::Login, hit(F::Retry)],
        ),
        (
            Backend::Codex,
            Cause::Quota,
            vec![hit(F::Retry), carry(Backend::Claude)],
        ),
        (
            Backend::Claude,
            Cause::Busy,
            vec![hit(F::Retry), carry(Backend::Codex)],
        ),
        (
            Backend::Antigravity,
            Cause::Network,
            vec![hit(F::Retry), carry(Backend::Claude), carry(Backend::Codex)],
        ),
        (
            Backend::Claude,
            Cause::Model,
            vec![hit(F::Model), hit(F::Retry)],
        ),
        // 没有连着时它没有模型可选。
        (Backend::Antigravity, Cause::Model, vec![hit(F::Retry)]),
        (
            Backend::Codex,
            Cause::Forbidden,
            vec![
                hit(F::Retry),
                ChatHit::Login,
                hit(F::Model),
                carry(Backend::Claude),
            ],
        ),
        // 只有一问，没有可压缩的。
        (Backend::Claude, Cause::Context, vec![hit(F::New)]),
    ];
    for (backend, cause, want) in cases {
        let mut chat = asked(backend);
        fail(&mut chat, Some(cause), "x");
        assert_eq!(buttons(&chat), want, "{backend:?} {cause:?}");
        for hit in want {
            assert!(!chat.fault_label(hit).is_empty());
            assert!(chat.fault_tip(hit).is_some(), "{hit:?}");
        }
    }
}

#[test]
fn a_program_that_is_not_there_is_told_from_the_start_error() {
    let dir = tempfile::tempdir().unwrap();
    for backend in Backend::ALL {
        let mut chat = Session {
            backend,
            dir: dir.path().to_path_buf(),
            ..Session::default()
        };
        chat.queue_for_test("还没发的");
        let missing = dir.path().join("没有这个程序.exe");
        for _ in 0..2 {
            let wake = Box::new(|| {});
            assert!(chat.launch(wake, Some(missing.clone()), None).is_err());
        }
        let fault = chat.fault().unwrap();
        assert_eq!(fault.cause, Some(Cause::NotInstalled));
        assert!(fault.raw.contains("没有这个程序.exe"));
        assert_eq!(buttons(&chat)[0], ChatHit::Fault(FaultHit::Settings));
        assert_eq!(buttons(&chat).len(), 2, "{:?}", buttons(&chat));
        assert_eq!(errors(&chat), 1, "重试又没找到：不堆");
        assert_eq!(chat.flow.waiting_for_test(), ["还没发的"]);
    }
}

#[test]
fn an_unknown_error_is_shown_as_it_is() {
    let mut chat = asked(Backend::Claude);
    fail(&mut chat, None, "error_max_turns");
    let fault = chat.fault().unwrap();
    assert_eq!((fault.cause, fault.open), (None, true));
    assert_eq!(fault.raw, "error_max_turns");
    assert_eq!(buttons(&chat), [ChatHit::Fault(FaultHit::Retry)]);
    // 不是出错结束的 `Error` 认不出时只在对话里说。
    let mut chat = asked(Backend::Codex);
    chat.apply(Event::Error("odd".into()));
    done(&mut chat);
    assert!(chat.fault().is_none());
}

#[test]
fn an_agent_that_quits_keeps_the_question_only_when_it_may_be_lost() {
    // 什么都没回：分不清收到没有。
    let mut chat = asked(Backend::Claude);
    chat.queue_for_test("排着的");
    chat.apply(Event::Exited(Some("exit code 1".into())));
    let fault = chat.fault().unwrap();
    assert_eq!(fault.cause, Some(Cause::Exited));
    assert_eq!(fault.raw, "exit code 1");
    assert_eq!(buttons(&chat), [ChatHit::Fault(FaultHit::Retry)]);
    assert!(!chat.prepare_retry());
    assert_eq!(chat.flow.waiting_for_test(), ["改一下登录", "排着的"]);
    assert!(!chat.send_next(|_, _, _| true), "不自动发");

    // 已经在做了：问题收到了，不放回去。
    let mut chat = asked(Backend::Codex);
    chat.apply(Event::Text("好的，先看看".into()));
    chat.apply(Event::Exited(None));
    assert!(!chat.prepare_retry());
    assert!(chat.flow.waiting_for_test().is_empty());

    // 闲着时退出不算出错。
    let mut chat = asked(Backend::Codex);
    done(&mut chat);
    chat.apply(Event::Exited(None));
    assert!(chat.fault().is_none());
}

#[test]
fn a_long_reconnect_can_be_stopped_and_clears_by_itself() {
    let mut chat = asked(Backend::Codex);
    let retry = |chat: &mut Session| {
        chat.apply(Event::Cause(Cause::Network));
        chat.apply(Event::Retrying(CODEX_WAIT.into()));
    };
    retry(&mut chat);
    assert!(chat.fault().is_none(), "偶尔断一下不打扰");
    retry(&mut chat);
    assert!(chat.busy());
    assert_eq!(buttons(&chat), [ChatHit::Fault(FaultHit::Stop)]);
    chat.apply(Event::Text("接上了".into()));
    assert!(chat.fault().is_none());
    retry(&mut chat);
    assert!(chat.fault().is_none(), "重新数");
}

#[test]
fn cards_fit_wide_and_narrow_panels_and_every_button_has_a_tip() {
    let cases = [
        (Backend::Claude, Cause::SignIn, CLAUDE_LOGIN, "sign-in"),
        (Backend::Codex, Cause::Quota, CODEX_QUOTA, "quota"),
        (Backend::Antigravity, Cause::SignIn, AGY_KEY, "key"),
        (
            Backend::Codex,
            Cause::Forbidden,
            "unexpected status 403 Forbidden: Country, region, or territory not supported, url: http://127.0.0.1:18977/o403/responses",
            "forbidden",
        ),
    ];
    for (i, (backend, cause, raw, name)) in cases.into_iter().enumerate() {
        let mut app = blank_app(i % 2 == 1);
        app.agent.chat.get_mut().saved_loaded = true;
        *app.agent.chat.get_mut() = asked(backend);
        app.agent.chat.get_mut().saved_loaded = true;
        app.show_agent_chat_tab();
        app.agent.view.input.set_text("草稿");
        app.agent.chat.get_mut().queue_for_test("排着的下一个问题");
        app.agent
            .chat
            .get_mut()
            .apply(Event::Text("先看看登录的代码。".into()));
        fail(&mut app.agent.chat.get_mut(), Some(cause), raw);
        for (width, size) in [(480.0, "wide"), (280.0, "narrow")] {
            app.terminal.width = width;
            app.relayout();
            shoot_if_asked(&mut app, &format!("agent-fault-{name}-{size}"));
            let mut want = buttons(&app.agent.chat.get());
            want.extend([FaultHit::Details, FaultHit::Close].map(ChatHit::Fault));
            for hit in want {
                let rect = app.agent_hit_rect(hit).unwrap();
                let card = app.agent.view.area;
                assert!(rect.x >= card.x && rect.right() <= card.right(), "{hit:?}");
                let hover = app.hover_at(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
                assert_eq!(hover, crate::app::Hover::Agent(AgentHover::Chat(hit)));
                assert!(hover.has_tooltip(), "{hit:?}");
                assert!(!app.agent_chat_tip(hit).unwrap().1.is_empty());
            }
            let rects: Vec<_> = (app.agent.view.hits.iter()).map(|(r, _)| *r).collect();
            for (a, first) in rects.iter().enumerate() {
                for second in &rects[a + 1..] {
                    let apart = first.right() <= second.x
                        || second.right() <= first.x
                        || first.bottom() <= second.y
                        || second.bottom() <= first.y;
                    assert!(apart, "{name} {size}: {first:?} {second:?}");
                }
            }
            assert!(app.agent.view.transcript.h > 60.0);
        }
        // 点开详情，复制，再关掉。
        app.press_agent_chat(ChatHit::Fault(FaultHit::Details));
        shoot_if_asked(&mut app, &format!("agent-fault-{name}-open"));
        assert!(app.agent_hit_rect(ChatHit::Fault(FaultHit::Copy)).is_some());
        app.press_agent_chat(ChatHit::Fault(FaultHit::Copy));
        app.press_agent_chat(ChatHit::Fault(FaultHit::Close));
        shoot_if_asked(&mut app, &format!("agent-fault-{name}-closed"));
        assert!(
            app.agent_hit_rect(ChatHit::Fault(FaultHit::Close))
                .is_none()
        );
        assert_eq!(app.agent.view.input.text(), "草稿");
        assert_eq!(
            app.agent.chat.get().flow.waiting_for_test(),
            ["排着的下一个问题"]
        );
    }
}

#[test]
fn the_buttons_open_the_model_list_and_a_terminal_with_the_login_command() {
    let mut app = blank_app(false);
    *app.agent.chat.get_mut() = asked(Backend::Codex);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    fail(&mut app.agent.chat.get_mut(), Some(Cause::Forbidden), "403");
    app.agent.chat.get_mut().changes.clear();
    assert!(
        app.agent
            .chat
            .get()
            .open_strip(Some(Strip::Changes))
            .is_none()
    );
    shoot_if_asked(&mut app, "agent-fault-model");
    app.press_agent_chat(ChatHit::Fault(FaultHit::Model));
    let menu = app.agent.view.menu.as_ref().unwrap();
    assert_eq!(menu.kind, MenuKind::Model);
    app.press_agent_chat(ChatHit::Login);
    assert_eq!(
        app.terminal.pending_input.as_deref(),
        Some(&b"codex login"[..])
    );
}

#[test]
fn a_signed_out_codex_shows_the_login_card_as_soon_as_it_opens() {
    let mut app = blank_app(true);
    app.agent.chat.get_mut().backend = Backend::Codex;
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    let mut chat = app.agent.chat.get_mut();
    chat.apply(Event::Ready {
        model: "gpt".into(),
    });
    chat.apply(Event::Session("s1".into()));
    chat.apply(Event::SignedOut);
    chat.apply(Event::Models(Vec::new()));
    let fault = chat.fault().unwrap();
    let (title, advice) = chat.fault_text(fault);
    assert_eq!(title, t!("agent-fault-signed-out", agent = "Codex"));
    assert!(advice.contains("codex login"), "{advice}");
    let shown = buttons(&chat);
    assert_eq!(
        shown[..2],
        [ChatHit::Login, ChatHit::Fault(FaultHit::Retry)]
    );
    assert!(chat.entries.is_empty(), "对话里不留记录");
    // 重试是重新启动、再看一次，不会替用户发「继续」。
    assert!(chat.fault_restarts() && !chat.prepare_retry());
    assert!(chat.flow.waiting_for_test().is_empty());
    drop(chat);
    for (width, size) in [(480.0, "wide"), (280.0, "narrow")] {
        app.terminal.width = width;
        app.relayout();
        shoot_if_asked(&mut app, &format!("agent-fault-signed-out-{size}"));
        assert!(app.agent_hit_rect(ChatHit::Login).is_some());
    }
    // 照样能提问：真的失败了再按那次的错误说。
    ask(&mut app.agent.chat.get_mut(), "改一下登录");
    assert!(app.agent.chat.get().fault().is_none());
}
