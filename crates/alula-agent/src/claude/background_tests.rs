//! 各行取自 Claude Code 2.1.358 的真实输出，去掉了用不到的字段。

use std::time::Duration;

use super::*;
use crate::chat::Protocol;

const DIR: &str = if cfg!(windows) {
    "C:/t/tasks"
} else {
    "/t/tasks"
};

fn feed(session: &mut Session, lines: &[&str]) -> Vec<Event> {
    (lines.iter())
        .flat_map(|line| Protocol::handle(session, &line.replace("DIR", DIR)).events)
        .filter(|e| matches!(e, Event::Background(_) | Event::SubAgent { .. }))
        .collect()
}

const CALL: &str = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"npm run dev","description":"Dev server","run_in_background":true}}]},"parent_tool_use_id":null}"#;
const CHANGED: &str = r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b1","task_type":"local_bash","description":"Dev server","start_time":1798219676551}]}"#;
const STARTED: &str = r#"{"type":"system","subtype":"task_started","task_id":"b1","run_id":"r","tool_use_id":"t1","description":"Dev server","is_backgrounded":true,"task_type":"local_bash","new_field":{"a":1}}"#;
const RESULT: &str = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"Command running in background with ID: b1.","is_error":false}]},"tool_use_result":{"stdout":"","backgroundTaskId":"b1","backgroundOutputPath":"DIR/b1.output"}}"#;
const NONE_LEFT: &str = r#"{"type":"system","subtype":"background_tasks_changed","tasks":[]}"#;

fn running() -> Session {
    let mut session = Session::default();
    let events = feed(&mut session, &[CALL, CHANGED, STARTED, RESULT]);
    let [
        Event::Background(Background::Started {
            id,
            kind: BackgroundKind::Command,
            title,
            command,
            ..
        }),
        Event::Background(Background::Output { id: same, file }),
    ] = &events[..]
    else {
        panic!("{events:?}");
    };
    assert_eq!((id.as_str(), same.as_str()), ("b1", "b1"));
    assert_eq!(
        (title.as_str(), command.as_str()),
        ("Dev server", "npm run dev")
    );
    assert_eq!(*file, PathBuf::from(format!("{DIR}/b1.output")));
    session
}

fn ends(events: &[Event]) -> Vec<(BackgroundEnd, Option<i64>)> {
    (events.iter())
        .filter_map(|e| match e {
            Event::Background(Background::Ended { end, exit, .. }) => Some((*end, *exit)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_background_command_runs_until_it_reports_how_it_ended() {
    let mut session = running();
    // 这一轮结束了，它还在跑。
    let turn = r#"{"type":"result","subtype":"success","is_error":false}"#;
    assert!(feed(&mut session, &[turn]).is_empty());
    let events = feed(
        &mut session,
        &[
            r#"{"type":"system","subtype":"task_updated","task_id":"b1","patch":{"status":"failed","end_time":1798219760416}}"#,
            r#"{"type":"system","subtype":"task_notification","task_id":"b1","tool_use_id":"t1","status":"failed","output_file":"DIR/b1.output","summary":"Background command \"Dev server\" failed with exit code 3","duration_ms":1186}"#,
            NONE_LEFT,
        ],
    );
    use BackgroundEnd::Failed;
    assert_eq!(ends(&events), [(Failed, None), (Failed, Some(3))]);
    assert!(matches!(
        events.last(),
        Some(Event::Background(Background::Ended { took: Some(took), error: None, .. }))
            if *took == Duration::from_millis(1186)
    ));
    assert!(session.stop_background("b1").is_none(), "已经结束");
}

#[test]
fn a_successful_exit_code_is_read_from_the_summary() {
    assert_eq!(
        exit_code("Background command \"x\" completed (exit code 0)"),
        Some(0)
    );
    assert_eq!(exit_code("done"), None);
}

#[test]
fn stopping_names_the_task_and_leaves_the_turn_alone() {
    let mut session = running();
    session.busy = true;
    let line = session.stop_background("b1").unwrap();
    assert!(line.contains(r#""subtype":"stop_task""#) && line.contains(r#""task_id":"b1""#));
    let events = feed(
        &mut session,
        &[
            r#"{"type":"system","subtype":"task_updated","task_id":"b1","patch":{"status":"killed"}}"#,
            r#"{"type":"system","subtype":"task_notification","task_id":"b1","status":"stopped","output_file":"DIR/b1.output","summary":"Dev server","duration_ms":5921}"#,
            NONE_LEFT,
            r#"{"type":"control_response","response":{"subtype":"success","request_id":"winc-stop-b1","response":{}}}"#,
        ],
    );
    use BackgroundEnd::Stopped;
    assert_eq!(ends(&events), [(Stopped, None), (Stopped, None)]);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::Background(Background::StopFailed { .. })))
    );
    assert!(session.busy());
}

#[test]
fn a_stop_that_did_not_work_is_reported_on_the_task() {
    for (reply, error) in [
        (
            r#""subtype":"error","error":"No such task""#,
            Some("No such task"),
        ),
        // 答了成功，但没有说它停下。
        (r#""subtype":"success","response":{}"#, None),
    ] {
        let mut session = running();
        session.stop_background("b1").unwrap();
        let line = format!(
            r#"{{"type":"control_response","response":{{"request_id":"winc-stop-b1",{reply}}}}}"#
        );
        let failed = Background::StopFailed {
            id: "b1".into(),
            error: error.map(str::to_owned),
        };
        assert_eq!(
            Protocol::handle(&mut session, &line).events,
            [Event::Background(failed)]
        );
    }
}

#[test]
fn foreground_commands_only_count_once_they_move_to_the_background() {
    let started = STARTED.replace(r#""is_backgrounded":true"#, r#""is_backgrounded":false"#);
    let done = r#"{"type":"system","subtype":"task_notification","task_id":"b1","status":"completed","output_file":"","summary":"Dev server","duration_ms":5096}"#;
    let mut session = Session::default();
    assert!(feed(&mut session, &[CALL, &started, done]).is_empty());

    for moved in [
        r#"{"type":"system","subtype":"task_updated","task_id":"b1","patch":{"is_backgrounded":true}}"#,
        CHANGED,
        RESULT,
    ] {
        let mut session = Session::default();
        let events = feed(&mut session, &[CALL, &started, moved]);
        assert!(
            matches!(&events[0], Event::Background(Background::Started { command, .. }) if command == "npm run dev"),
            "{moved}: {events:?}"
        );
    }
    // 旧版本没有这个字段：看调用的参数。
    let old = STARTED.replace(r#""is_backgrounded":true,"#, "");
    assert_eq!(feed(&mut Session::default(), &[CALL, &old]).len(), 1);
    assert!(feed(&mut Session::default(), &[&old]).is_empty());
}

#[test]
fn a_background_agent_stays_running_after_its_call_returns() {
    let mut session = Session::default();
    let events = feed(
        &mut session,
        &[
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a","name":"Agent","input":{"description":"Tiny","prompt":"x","run_in_background":true}}]},"parent_tool_use_id":null}"#,
            r#"{"type":"system","subtype":"task_started","task_id":"k","tool_use_id":"a","description":"Tiny","subagent_type":"general-purpose","is_backgrounded":true,"task_type":"local_agent"}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a","content":[{"type":"text","text":"Async agent launched successfully."}]}]}}"#,
            r#"{"type":"system","subtype":"task_progress","task_id":"k","description":"Running x","usage":{"tool_uses":1}}"#,
        ],
    );
    let agents: Vec<_> = (events.iter())
        .filter_map(|e| match e {
            Event::SubAgent { id, done, .. } => Some((id.as_str(), *done)),
            _ => None,
        })
        .collect();
    assert_eq!(agents, [("a", None), ("a", None)], "还没做完");
    let progress = session.handle(
        r#"{"type":"system","subtype":"task_progress","task_id":"k","description":"Running x"}"#,
    );
    assert!(
        matches!(&progress.events[..], [Event::SubAgentDetail(id, crate::chat::AgentDetail::Activity(text))] if id == "a" && text == "Running x")
    );
    let reply = session.handle(r#"{"type":"assistant","parent_tool_use_id":"a","message":{"content":[{"type":"text","text":"Tests passed"}]}}"#);
    assert!(
        matches!(&reply.events[..], [Event::SubAgentDetail(id, crate::chat::AgentDetail::Output(text))] if id == "a" && text == "Tests passed")
    );
    let events = feed(
        &mut session,
        &[
            r#"{"type":"system","subtype":"task_notification","task_id":"k","tool_use_id":"a","status":"completed","output_file":"DIR/k.output","summary":"done"}"#,
        ],
    );
    assert!(matches!(&events[0], Event::SubAgent { id, done: Some(true), .. } if id == "a"));
    assert_eq!(ends(&events), [(BackgroundEnd::Done, None)]);
    assert_eq!(events.len(), 2, "整段记录不当作输出：{events:?}");
}

#[test]
fn tasks_that_vanish_and_messages_it_does_not_know_do_no_harm() {
    let mut session = running();
    let odd = [
        r#"{"type":"system","subtype":"task_updated","task_id":"b1"}"#,
        r#"{"type":"system","subtype":"task_updated","task_id":"b1","patch":{"status":"paused"}}"#,
        r#"{"type":"system","subtype":"task_notification","task_id":"zz","status":"completed"}"#,
        r#"{"type":"system","subtype":"task_notification","task_id":"b1","status":"new"}"#,
        r#"{"type":"system","subtype":"background_tasks_changed"}"#,
        r#"{"type":"system","subtype":"task_started"}"#,
        r#"{"type":"system","subtype":"task_started","task_id":"h","is_backgrounded":true,"skip_transcript":true}"#,
        r#"{"type":"system","subtype":"task_dreamed","task_id":"b1"}"#,
    ];
    assert!(feed(&mut session, &odd).is_empty());
    let gone = feed(&mut session, &[NONE_LEFT]);
    assert_eq!(ends(&gone), [(BackgroundEnd::Unknown, None)]);
    assert!(feed(&mut session, &[NONE_LEFT]).is_empty());
}

/// 真实的 Claude：后台命令开始、输出写进它说的文件、停止，这一轮照常结束。
#[test]
#[ignore = "需要本机的 claude，会用少量额度"]
fn the_real_claude_runs_and_stops_a_background_command() {
    use crate::chat::live::{until, updates_until};
    use crate::chat::{Backend, Chat, Input, Settings};

    let dir = std::env::temp_dir().join(format!("alula-agent-background-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let settings = Settings {
        model: Some("haiku".into()),
        mode: Some("bypassPermissions".into()),
        ..Default::default()
    };
    let chat = Chat::start(Backend::Claude, &dir, &settings, None, None, || {}).unwrap();
    let shell = if cfg!(windows) { "PowerShell" } else { "Bash" };
    chat.ask(vec![Input::Text(format!(
        "Call the {shell} tool once with run_in_background=true and command `echo alula-tick; sleep 120`, \
         then reply ok. Do not check its output."
    ))]);
    let seen = updates_until(&chat, |e| matches!(e, Event::TurnDone { .. }));
    let id = (seen.iter())
        .find_map(|u| match u {
            Background::Started { id, command, .. } if command.contains("alula-tick") => Some(id),
            _ => None,
        })
        .unwrap();
    let file = (seen.iter())
        .find_map(|u| match u {
            Background::Output { file, .. } => Some(file),
            _ => None,
        })
        .unwrap();
    until(|| std::fs::read_to_string(file).is_ok_and(|t| t.contains("alula-tick")));
    assert!(chat.stop_background(id));
    let ended = |e: &Event| matches!(e, Event::Background(Background::Ended { .. }));
    let seen = updates_until(&chat, ended);
    assert!(
        matches!(
            &seen[..],
            [Background::Ended {
                end: BackgroundEnd::Stopped,
                ..
            }]
        ),
        "{seen:?}"
    );
    assert!(!chat.stop_background(id));
    drop(chat);
    let _ = std::fs::remove_dir_all(&dir);
}
