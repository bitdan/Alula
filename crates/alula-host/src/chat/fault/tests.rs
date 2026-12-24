//! 事件里的错误文字取自真实程序的输出（Claude Code 2.1.353、codex-cli 0.179.0、agy 1.6.1，用
//! 临时的空配置连本机的假接口）；各家原始消息怎么变成这些事件，见 `alula_agent::failure` 的测试。

use super::*;
use crate::chat::phone::Talk;
use alula_agent::chat::Past;
use alula_remote::Conversation as _;

const CLAUDE_LOGIN: &str = "Not logged in · Please run /login";

const CODEX_QUOTA: &str = "Quota exceeded. Check your plan and billing details.";

const AGY_KEY: &str = r#"request failed (code 401): {"error":{"type":"invalid_request_error","code":"invalid_api_key","message":"Incorrect API key provided: sk-abc12345678901234567890.","param":null}}"#;

const TOO_LONG: &str = "Prompt is too long";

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

fn errors(chat: &Session) -> usize {
    (chat.entries.iter())
        .filter(|e| e.kind == EntryKind::Error)
        .count()
}

#[test]
fn codex_says_a_failure_twice_but_there_is_one_card_and_one_entry() {
    let mut chat = asked(Backend::Codex);
    chat.apply(Event::Cause(Cause::Quota));
    chat.apply(Event::Error(CODEX_QUOTA.into()));
    fail(&mut chat, Some(Cause::Quota), CODEX_QUOTA);
    assert_eq!(errors(&chat), 1);
    let entry = chat.entries.last().unwrap().revision;
    assert!(chat.fault_hides(entry), "卡片说着，对话里不重复");
    assert_eq!(chat.fault().unwrap().cause, Some(Cause::Quota));

    // 关掉以后它回到对话里。
    chat.close_fault();
    assert!(chat.fault().is_none());
    assert_ne!(chat.entries.last().unwrap().revision, entry, "要重新排");
    assert!(!chat.fault_hides(chat.entries.last().unwrap().revision));
}

#[test]
fn keys_never_reach_the_card_or_the_conversation() {
    let mut chat = asked(Backend::Antigravity);
    fail(&mut chat, Some(Cause::SignIn), AGY_KEY);
    assert!(chat.fault().unwrap().raw.contains("Incorrect API key"));
    assert!(!chat.fault().unwrap().raw.contains("abc123"));
    assert!(chat.entries.iter().all(|e| !e.text.contains("abc123")));
}

#[test]
fn retrying_says_continue_and_never_repeats_the_question() {
    let mut chat = asked(Backend::Codex);
    chat.queue_for_test("排着的");
    fail(&mut chat, Some(Cause::Network), "stream disconnected");
    assert_eq!(chat.flow.waiting_for_test(), ["排着的"]);
    assert!(chat.prepare_retry());
    let go_on = t!("agent-limit-continue-prompt");
    assert_eq!(chat.flow.waiting_for_test(), [go_on, "排着的"]);
    // 只发这一句，排着的仍由用户发。
    chat.flow.send_one();
    let mut sent = Vec::new();
    assert!(chat.send_next(|_, input, _| {
        sent = input;
        true
    }));
    assert_eq!(sent, [Input::Text(go_on.into())]);
    assert!(chat.fault().is_none(), "又问了：卡片消失");
    done(&mut chat);
    assert!(!chat.send_next(|_, _, _| true));
    assert_eq!(chat.flow.waiting_for_test(), ["排着的"]);
}

#[test]
fn a_question_that_can_not_be_continued_waits_for_the_user() {
    let mut chat = asked(Backend::Claude);
    chat.session = None;
    fail(&mut chat, Some(Cause::SignIn), CLAUDE_LOGIN);
    assert!(!chat.prepare_retry());
    assert_eq!(chat.flow.waiting_for_test(), ["改一下登录"]);
    assert!(chat.flow.can_resume() && !chat.send_next(|_, _, _| true));
    // 再点一次也只有一份。
    assert!(!chat.prepare_retry());
    assert_eq!(chat.flow.waiting_for_test(), ["改一下登录"]);
}

#[test]
fn a_card_goes_away_after_a_good_turn_or_in_another_conversation() {
    let mut chat = asked(Backend::Claude);
    fail(&mut chat, Some(Cause::Busy), "529 Overloaded");
    ask(&mut chat, "再来");
    assert!(chat.fault().is_none());
    done(&mut chat);
    assert!(chat.fault().is_none());
    fail(&mut chat, Some(Cause::Context), TOO_LONG);
    chat.apply(Event::Compaction(true));
    assert!(chat.fault().is_none(), "压缩好了");
    fail(&mut chat, Some(Cause::Busy), "529 Overloaded");
    chat.reset_conversation();
    assert!(chat.fault().is_none());
}

#[test]
fn retrying_a_failed_compaction_never_sends_a_question() {
    for backend in Backend::ALL {
        let mut chat = asked(backend);
        done(&mut chat);
        chat.compaction_requested();
        fail(&mut chat, Some(Cause::Busy), "529 Overloaded");
        assert!(chat.fault().unwrap().compacting);
        assert!(!chat.prepare_retry(), "{backend:?}");
        assert!(chat.flow.waiting_for_test().is_empty(), "{backend:?}");
        // 之后普通的问题出错，照旧接着答。
        ask(&mut chat, "再来");
        fail(&mut chat, Some(Cause::Busy), "529 Overloaded");
        assert!(!chat.fault().unwrap().compacting);
        // 自己输入的命令也认得。
        ask(&mut chat, "/compact");
        fail(&mut chat, Some(Cause::Busy), "529 Overloaded");
        assert!(chat.fault().unwrap().compacting);
    }
}

/// 历史分页读，没登录的答复先到：卡片留着，历史照样接上。
#[test]
fn the_login_card_stays_when_the_history_arrives_after_it() {
    for resumed in [false, true] {
        let mut chat = Session {
            backend: Backend::Codex,
            ..Session::default()
        };
        chat.flow.opening = true;
        if resumed {
            chat.flow.resume = Some("s1".into());
            chat.flow.restore_history = true;
        }
        chat.apply(Event::SignedOut);
        assert!(chat.flow.opening, "还在打开");
        for event in [
            Event::Ready {
                model: "gpt".into(),
            },
            Event::Session("s1".into()),
            Event::CanRevert,
            Event::History(vec![
                Past::Turn("a".into()),
                Past::User("改登录".into()),
                Past::Assistant("改好了".into()),
            ]),
        ] {
            chat.apply(event);
        }
        let fault = chat.fault().unwrap();
        assert_eq!(fault.cause, Some(Cause::SignIn));
        assert!(chat.fault_text(fault).1.contains("codex login"));
        assert_eq!(chat.entries[0].text, "改登录");
        assert_eq!(chat.entries[0].turn.as_deref(), Some("a"));
        assert_eq!(chat.entries[1].text, "改好了");
        assert!(!chat.flow.opening && !chat.flow.failed);
        assert_eq!(chat.session.as_deref(), Some("s1"));
    }
}

#[test]
fn being_signed_out_does_not_hide_a_more_specific_error() {
    let mut chat = asked(Backend::Codex);
    fail(&mut chat, Some(Cause::Quota), CODEX_QUOTA);
    chat.apply(Event::SignedOut);
    assert_eq!(chat.fault().unwrap().cause, Some(Cause::Quota));
}

/// 手机上没有卡片：没登录、没装时，对话里说清楚要在哪台电脑上做什么；别的错误只有原文。
#[test]
fn the_phone_is_told_what_to_do_on_the_computer() {
    let last = |chat: &Session| Talk(chat).entry(chat.entries.len() - 1).text.into_owned();
    let mut chat = Session::default();
    fail(&mut chat, Some(Cause::SignIn), CLAUDE_LOGIN);
    let said = last(&chat);
    assert!(said.starts_with(&chat.entries.last().unwrap().text));
    assert!(said.contains("claude auth login"), "{said}");
    assert!(said.contains(&crate::phone::address::computer_name()));

    let mut chat = Session::default();
    fail(&mut chat, Some(Cause::Network), "connection refused");
    assert_eq!(last(&chat), chat.entries.last().unwrap().text);
}
