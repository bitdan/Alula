//! 各行取自 codex-cli 0.180.0 的 app-server 的真实输出，去掉了用不到的字段。

use super::*;

const COMMAND: &str = r#""type":"commandExecution","command":"\"pwsh.exe\" -Command 'npm run dev'","source":"unifiedExecStartup","commandActions":[{"type":"unknown","command":"npm run dev"}]"#;

fn started(id: &str, process: &str) -> String {
    format!(
        r#"{{"method":"item/started","params":{{"threadId":"t","item":{{"id":"{id}","processId":"{process}","status":"inProgress",{COMMAND}}}}}}}"#
    )
}

fn completed(id: &str, status: &str, exit: i64) -> String {
    format!(
        r#"{{"method":"item/completed","params":{{"threadId":"t","item":{{"id":"{id}","processId":"9","status":"{status}","exitCode":{exit},"durationMs":7321,"aggregatedOutput":"tick\r\ntock\r\n",{COMMAND}}}}}}}"#
    )
}

const TURN_DONE: &str = r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"u","status":"completed","error":null}}}"#;

fn session() -> Session {
    let mut session = Session::default();
    session.opening(std::path::Path::new("."), None);
    session.handle(r#"{"id":2,"result":{"thread":{"id":"t"}}}"#);
    session
}

fn updates(handled: &Handled) -> Vec<&Background> {
    (handled.events.iter())
        .filter_map(|e| match e {
            Event::Background(update) => Some(update),
            _ => None,
        })
        .collect()
}

/// 最后发出的请求的编号。
fn asked(session: &Session) -> u64 {
    session.next_id
}

#[test]
fn a_command_that_outlives_the_turn_is_a_background_task() {
    let mut session = session();
    assert!(updates(&session.handle(&started("a", "1"))).is_empty());
    let out = session.handle(TURN_DONE);
    assert!(
        matches!(updates(&out)[..], [Background::Started { id, command, .. }] if id == "a" && command == "npm run dev")
    );
    assert!(
        out.send
            .iter()
            .any(|l| l.contains("thread/backgroundTerminals/list"))
    );
    assert!(!session.busy(), "核对不算在回答");
    let list = format!(
        r#"{{"id":{},"result":{{"data":[{{"itemId":"a","processId":"1","command":"npm run dev"}}],"nextCursor":null}}}}"#,
        asked(&session)
    );
    assert!(updates(&session.handle(&list)).is_empty(), "还在");
    let out = session.handle(&completed("a", "failed", 3));
    assert!(matches!(
        updates(&out)[..],
        [Background::Ended { end: BackgroundEnd::Failed, exit: Some(3), took: Some(_), output: Some(text), .. }]
            if text == "tick\r\ntock\r\n"
    ));
}

#[test]
fn a_command_the_model_no_longer_waits_for_is_shown_before_the_turn_ends() {
    let mut session = session();
    session.handle(&started("a", "1"));
    assert!(
        updates(&session.handle(&started("b", "2"))).is_empty(),
        "同时运行的"
    );
    assert!(updates(&session.handle(&completed("b", "completed", 0))).is_empty());
    let said = r#"{"method":"item/started","params":{"threadId":"t","item":{"id":"m","type":"reasoning"}}}"#;
    let out = session.handle(said);
    assert!(matches!(updates(&out)[..], [Background::Started { id, .. }] if id == "a"));
    assert!(updates(&session.handle(said)).is_empty(), "只报一次");
}

#[test]
fn commands_missing_from_the_list_are_gone_and_old_versions_say_nothing() {
    let mut session = session();
    session.handle(&started("a", "1"));
    session.handle(TURN_DONE);
    let error = format!(
        r#"{{"id":{},"error":{{"code":-32600,"message":"unknown variant"}}}}"#,
        asked(&session)
    );
    assert!(session.handle(&error).events.is_empty());
    session.handle(TURN_DONE);
    let empty = format!(
        r#"{{"id":{},"result":{{"data":[],"nextCursor":null}}}}"#,
        asked(&session)
    );
    let out = session.handle(&empty);
    assert_eq!(
        updates(&out),
        [&Background::ended("a", BackgroundEnd::Unknown)]
    );
}

#[test]
fn stopping_uses_the_process_and_says_when_it_did_not_work() {
    let mut session = session();
    session.handle(&started("a", "95104"));
    session.handle(TURN_DONE);
    assert!(session.stop_command("zz").is_none());
    for (reply, error) in [
        (r#""result":{"terminated":false}"#, None),
        (r#""error":{"message":"no"}"#, Some("no")),
    ] {
        let line = session.stop_command("a").unwrap();
        assert!(line.contains(r#""processId":"95104""#) && line.contains(r#""threadId":"t""#));
        let out = session.handle(&format!(r#"{{"id":{},{reply}}}"#, asked(&session)));
        let error = error.map(str::to_owned);
        let failed = Background::StopFailed {
            id: "a".into(),
            error,
        };
        assert_eq!(updates(&out), [&failed]);
        assert_eq!(out.events.len(), 1);
    }
    session.stop_command("a").unwrap();
    let reply = format!(
        r#"{{"id":{},"result":{{"terminated":true}}}}"#,
        asked(&session)
    );
    assert!(session.handle(&reply).events.is_empty());
    let out = session.handle(&completed("a", "failed", -1));
    assert!(matches!(
        updates(&out)[..],
        [Background::Ended { exit: Some(-1), .. }]
    ));
}

#[test]
fn other_commands_never_become_background_tasks() {
    let mut session = session();
    let user = started("a", "1").replace("unifiedExecStartup", "userShell");
    let no_process = started("b", "");
    session.handle(&user);
    session.handle(&no_process);
    assert!(updates(&session.handle(TURN_DONE)).is_empty());
}

#[test]
fn only_the_end_of_a_long_output_is_kept() {
    let text = "头".to_owned() + &"x".repeat(OUTPUT_LIMIT);
    assert_eq!(tail(&text).chars().count(), OUTPUT_LIMIT);
    assert!(!tail(&text).contains('头'));
    assert_eq!(tail("短"), "短");
}

/// 真实的 codex：模型服务是本机的假服务，要它运行一条很久的命令，再结束这一轮。
#[test]
#[ignore = "需要本机的 codex；CODEX_HOME 设成临时目录，里面的 config.toml 指向本机的假模型服务"]
fn the_real_codex_keeps_and_stops_a_background_command() {
    use crate::chat::live::updates_until;
    use crate::chat::{Backend, Chat, Input, Settings};

    let home = std::path::PathBuf::from(std::env::var_os("CODEX_HOME").unwrap());
    let config = std::fs::read_to_string(home.join("config.toml")).unwrap();
    assert!(config.contains("http://127.0.0.1:"), "只能连本机的假服务");
    let settings = Settings {
        mode: Some("full-access".into()),
        ..Default::default()
    };
    let chat = Chat::start(Backend::Codex, &home, &settings, None, None, || {}).unwrap();
    chat.ask(vec![Input::Text("go".into())]);
    let seen = updates_until(&chat, |e| matches!(e, Event::TurnDone { .. }));
    let [Background::Started { id, .. }] = &seen[..] else {
        panic!("{seen:?}");
    };
    assert!(chat.stop_background(id));
    let ended = |e: &Event| matches!(e, Event::Background(Background::Ended { .. }));
    let seen = updates_until(&chat, ended);
    assert!(
        matches!(&seen[..], [Background::Ended { exit: Some(-1), .. }]),
        "{seen:?}"
    );
}
