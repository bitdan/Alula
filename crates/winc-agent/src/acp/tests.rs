use super::*;
use crate::chat::{Backend, Chat, Past, StepStatus};
use std::io::BufReader;

const INITIALIZED: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"sessionCapabilities":{"list":{},"resume":{}},"promptCapabilities":{"image":true}}}}"#;
const OPENED: &str = r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s","configOptions":[
{"id":"model","type":"select","currentValue":"a","options":[{"value":"a","name":"A"},{"value":"b","name":"B"}]},
{"id":"mode","type":"select","currentValue":"ask","options":[{"value":"ask","name":"Ask"},{"value":"plan","name":"Plan"}]},
{"id":"thought_level","type":"select","currentValue":"high","options":[{"value":"high","name":"High"}]}]}}"#;
const PERMISSION: &str = r#"{"jsonrpc":"2.0","id":"permit","method":"session/request_permission","params":{"sessionId":"s","toolCall":{"toolCallId":"t","title":"Edit"},"options":[{"kind":"allow_once","optionId":"yes"},{"kind":"allow_always","optionId":"keep"},{"kind":"reject_once","optionId":"no"},{"kind":"unknown","optionId":"other"}]}}"#;

fn input() -> Vec<Input> {
    vec![Input::Text("问题\n第二行".into())]
}

fn opening(resume: Option<&str>) -> Session {
    let mut session = Session::default();
    let lines = session.opening(Path::new("."), resume);
    let msg = Json::parse(&lines[0]).unwrap();
    assert_eq!(text(&msg, "method"), "initialize");
    let params = field(&msg, "params");
    assert_eq!(field(params, "protocolVersion").as_number(), Some(1.0));
    assert_eq!(
        field(params, "clientCapabilities").compact(),
        r#"{"elicitation":{"form":{}}}"#
    );
    let out = session.handle(INITIALIZED);
    assert_eq!(out.send.len(), 1);
    let request = Json::parse(&out.send[0]).unwrap();
    assert_eq!(
        text(&request, "method"),
        if resume.is_some() {
            "session/load"
        } else {
            "session/new"
        }
    );
    assert_eq!(
        field(&request, "params")
            .get("sessionId")
            .and_then(Json::as_str),
        resume
    );
    session
}

fn ready() -> Session {
    let mut session = opening(None);
    let out = session.handle(OPENED);
    assert!(out.send.is_empty());
    assert!(
        matches!(&out.events[..],[Event::Session(id),Event::SessionOptions(opts),Event::Ready{model}] if id=="s" && opts.history && model=="a")
    );
    session
}

fn talking() -> Session {
    let mut session = ready();
    let lines = session.ask(input());
    assert_eq!(lines[0].lines().count(), 1);
    assert!(lines[0].contains("session/prompt"));
    session
}

fn update(session: &mut Session, update: &str) -> Vec<Event> {
    session.handle(&format!(r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{update}}}}}"#)).events
}

#[test]
fn streaming_thought_messages_plan_and_steering() {
    let mut s = talking();
    let events = update(
        &mut s,
        r#"{"sessionUpdate":"agent_thought_chunk","content":{"text":"想"}}"#,
    );
    assert_eq!(events.first(), Some(&Event::TurnStarted));
    assert!(events.contains(&Event::Thinking("想".into())));
    let events = update(
        &mut s,
        r#"{"sessionUpdate":"agent_message_chunk","messageId":"m","content":{"text":"答"}}"#,
    );
    assert_eq!(events, [Event::ThinkingDone, Event::Text("答".into())]);
    assert_eq!(
        update(
            &mut s,
            r#"{"sessionUpdate":"agent_message_chunk","messageId":"m","content":{"text":"案"}}"#
        ),
        [Event::Text("案".into())]
    );
    let events = update(
        &mut s,
        r#"{"sessionUpdate":"plan","entries":[{"content":"检查","status":"in_progress"}]}"#,
    );
    assert!(matches!(&events[..],[Event::Plan(steps)] if steps[0].status==StepStatus::Active));
    assert!(s.steer(&input()).unwrap().contains("session/prompt"));
    assert!(
        s.handle(r#"{"id":4,"result":{"stopReason":"end_turn"}}"#)
            .events
            .is_empty()
    );
    assert!(s.busy());
    let done = s.handle(r#"{"id":3,"result":{"stopReason":"end_turn"}}"#);
    assert_eq!(
        done.events,
        [Event::TurnDone {
            status: "completed".into(),
            error: None
        }]
    );
    assert!(!s.busy());
}

#[test]
fn provider_error_split_across_chunks_is_preserved() {
    let mut s = talking();
    for part in ["⚠ agent ", "executor error: Error 404"] {
        let update = update(
            &mut s,
            &format!(r#"{{"sessionUpdate":"agent_message_chunk","content":{{"text":"{part}"}}}}"#),
        );
        assert!(update.contains(&Event::Text(part.into())));
    }
    assert_eq!(
        s.handle(r#"{"id":3,"result":{"stopReason":"end_turn"}}"#)
            .events,
        [Event::TurnDone {
            status: "failed".into(),
            error: None
        }]
    );
}

#[test]
fn only_successful_tools_record_exact_file_contents() {
    let mut s = talking();
    let start = r#"{"sessionUpdate":"tool_call","toolCallId":"t","kind":"edit","title":"Edit","content":[{"type":"diff","path":"a","oldText":"x\r\nold","newText":"x\r\nnew"}]}"#;
    assert!(matches!(
        &update(&mut s, start)[..],
        [
            Event::TurnStarted,
            Event::ToolActivity { outcome: None, .. }
        ]
    ));
    let finish = update(
        &mut s,
        r#"{"sessionUpdate":"tool_call_update","toolCallId":"t","status":"completed","content":[{"type":"content","content":{"type":"text","text":"ok"}}]}"#,
    );
    let [
        Event::ToolActivity {
            outcome: Some(outcome),
            ..
        },
        Event::Files(changes),
    ] = &finish[..]
    else {
        panic!("{finish:?}")
    };
    assert_eq!(outcome.output, "ok");
    assert_eq!(changes[0].original.as_deref(), Some("x\r\nold"));
    assert_eq!(changes[0].written.as_deref(), Some("x\r\nnew"));
    assert!(changes[0].diff.contains("-old"));
    update(&mut s, start);
    assert!(matches!(
        &update(
            &mut s,
            r#"{"sessionUpdate":"tool_call_update","toolCallId":"t","status":"failed"}"#
        )[..],
        [Event::ToolActivity { .. }]
    ));
}

#[test]
fn approval_replies_use_only_offered_ids_and_cancel_drains_requests() {
    let mut s = talking();
    for (decision, expected) in [
        (Decision::Allow, "yes"),
        (Decision::AllowAndRemember, "keep"),
        (Decision::Deny, "no"),
    ] {
        let out = s.handle(PERMISSION);
        let [Event::Approval(card)] = &out.events[..] else {
            panic!()
        };
        assert_eq!(
            card.decisions,
            [Decision::Allow, Decision::AllowAndRemember, Decision::Deny]
        );
        assert!(s.approve(&card.id, Decision::Cancel).is_empty());
        let reply = Json::parse(&s.approve(&card.id, decision)[0]).unwrap();
        assert_eq!(text(&reply, "id"), "permit");
        assert_eq!(
            text(field(field(&reply, "result"), "outcome"), "optionId"),
            expected
        );
    }
    s.handle(PERMISSION);
    let cancel = s.interrupt();
    assert!(cancel[0].contains("session/cancel"));
    assert!(cancel[1].contains(r#""outcome":"cancelled""#));
    assert!(s.approve(&string("permit"), Decision::Allow).is_empty());
    assert!(s.handle(PERMISSION).send[0].contains("cancelled"));
    assert_eq!(
        s.handle(r#"{"id":3,"result":{"stopReason":"cancelled"}}"#)
            .events,
        [Event::TurnDone {
            status: "interrupted".into(),
            error: None
        }]
    );
}

#[test]
fn form_answers_and_unknown_methods() {
    let mut s = talking();
    let events=s.handle(r#"{"method":"elicitation/create","id":3,"params":{"mode":"form","message":"Color?","requestedSchema":{"type":"object","properties":{"color":{"type":"string","enum":["red","blue"]}}}}}"#).events;
    assert!(matches!(&events[..], [Event::Question(_)]));
    let reply = s.answer(&Json::Number(3.0), Some(vec![vec!["red".into()]]));
    assert!(reply[0].contains(r#""color":"red""#));
    let unknown = s.handle(r#"{"method":"fs/read_text_file","id":"x"}"#);
    assert!(unknown.send[0].contains("-32601"));
    assert!(unknown.send[0].contains(r#""id":"x""#));
    assert_eq!(s.handle(r#"{"method":"unknown"}"#), Handled::default());
}

#[test]
fn authentication_failure_keeps_the_question_for_a_new_connection() {
    let mut first = opening(None);
    assert!(first.ask(input()).is_empty());
    let out =
        first.handle(r#"{"id":2,"error":{"code":-32000,"message":"Authentication required"}}"#);
    let [Event::AuthenticationRequired(Some(saved))] = &out.events[..] else {
        panic!()
    };
    assert_eq!(saved, &input());
    let mut retry = opening(None);
    retry.ask(saved.clone());
    let opened = retry.handle(OPENED);
    assert!(opened.send[0].contains(r#"问题\n第二行"#));
}

#[test]
fn options_are_session_specific_and_model_changes_replace_efforts() {
    let mut s = ready();
    let settings = Settings {
        model: Some("b".into()),
        ..Settings::default()
    };
    let change = s.configure(&settings);
    assert_eq!(change.len(), 1);
    assert!(change[0].contains("session/set_config_option"));
    assert!(change[0].contains(r#""configId":"model""#));
    let out=s.handle(r#"{"id":3,"result":{"configOptions":[{"id":"thought_level","type":"select","currentValue":"low","options":[{"value":"low","name":"Low"}]},{"id":"model","type":"select","currentValue":"b","options":[{"value":"b","name":"B"}]}]}}"#);
    assert!(
        matches!(&out.events[..],[Event::SessionOptions(opts)] if opts.current.model.as_deref()==Some("b") && opts.efforts[0].value=="low" && opts.modes.is_empty())
    );
    let mut s = ready();
    let mut settings = Settings {
        mode: Some("not-offered".into()),
        ..Settings::default()
    };
    assert!(s.configure(&settings).is_empty());
    settings.mode = Some("plan".into());
    assert!(s.configure(&settings)[0].contains("session/set_mode"));
    s.handle(r#"{"id":3,"result":{}}"#);
    assert_eq!(s.options.current.mode.as_deref(), Some("plan"));
}

#[test]
fn list_and_load_replay_history_without_registering_old_edits() {
    let mut s = ready();
    assert!(s.list().first().unwrap().contains("session/list"));
    let first=s.handle(r#"{"id":3,"result":{"sessions":[{"sessionId":"s","title":"old","updatedAt":"1970-01-01T00:00:01Z"}],"nextCursor":"next"}}"#);
    assert!(first.send[0].contains("next"));
    let out=s.handle(r#"{"id":4,"result":{"sessions":[{"sessionId":"other","updatedAt":"1970-01-01T08:00:30.123+08:00"}]}}"#);
    assert!(
        matches!(&out.events[..],[Event::Sessions(items)] if items.len()==2 && items[0].updated==30 && items[1].updated==1)
    );
    let mut s = opening(Some("s"));
    for item in [
        r#"{"sessionUpdate":"user_message_chunk","content":{"text":"Q"}}"#,
        r#"{"sessionUpdate":"agent_message_chunk","content":{"text":"A"}}"#,
        r#"{"sessionUpdate":"agent_message_chunk","content":{"text":"B"}}"#,
        r#"{"sessionUpdate":"tool_call","title":"Edit","content":[{"type":"diff","path":"old","newText":"old"}]}"#,
    ] {
        assert!(update(&mut s, item).is_empty());
    }
    let opened = s.handle(r#"{"id":2,"result":{}}"#);
    assert_eq!(
        opened.events[0],
        Event::History(vec![
            Past::User("Q".into()),
            Past::Assistant("AB".into()),
            Past::Step {
                text: "Edit".into(),
                ok: true,
                output: String::new(),
            }
        ])
    );
    assert_eq!(opened.events[1], Event::Session("s".into()));
}

#[test]
fn listing_asks_for_the_sessions_without_opening_one() {
    let mut s = Session::default();
    let first = s.listing(Path::new("."));
    assert!(first.len() == 1 && first[0].contains("initialize"));
    let out = s.handle(INITIALIZED);
    assert!(out.send.len() == 1 && out.send[0].contains("session/list"));

    let mut s = Session::default();
    s.listing(Path::new("."));
    let out = s.handle(r#"{"id":1,"result":{"protocolVersion":1,"agentCapabilities":{}}}"#);
    assert_eq!(out.events, [Event::IncompatibleSession], "不会列的");
    assert!(out.send.is_empty());
}

#[test]
fn partial_reads_and_oversized_lines() {
    let mut stream = BufReader::with_capacity(1, "一\r\n二\n".as_bytes());
    assert_eq!(lines::next(&mut stream).unwrap().unwrap(), "一\r\n");
    assert_eq!(lines::next(&mut stream).unwrap().unwrap(), "二\n");
    assert_eq!(lines::next(&mut stream).unwrap(), None);
    let bytes = vec![b'x'; lines::LIMIT + 1];
    assert!(lines::next(&mut bytes.as_slice()).is_err());
}

#[test]
fn custom_launcher_receives_acp_and_unexpected_exit_is_reported() {
    let dir = std::env::temp_dir().join(format!("acp-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join(if cfg!(windows) {
        "fake agent.cmd"
    } else {
        "fake agent"
    });
    let result = r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#;
    let body = if cfg!(windows) {
        format!(
            "@echo off\r\nif not \"%~1\"==\"acp\" exit /b 1\r\nif not \"%~2\"==\"\" exit /b 1\r\nset /p a=\r\necho {INITIALIZED}\r\nset /p b=\r\necho {result}\r\nset /p c=\r\nexit /b 3\r\n"
        )
    } else {
        format!(
            "#!/bin/sh\n[ \"$*\" = acp ] || exit 1\nread -r a\necho '{INITIALIZED}'\nread -r b\necho '{result}'\nread -r c\nexit 3\n"
        )
    };
    std::fs::write(&script, body).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let chat = Chat::start(
        Backend::Antigravity,
        &dir,
        &Settings::default(),
        None,
        Some(&script),
        || {},
    )
    .unwrap();
    chat.ask(input());
    let start = std::time::Instant::now();
    let mut ready = false;
    loop {
        assert!(start.elapsed().as_secs() < 10);
        match chat.try_recv() {
            Some(Event::Ready { .. }) => ready = true,
            Some(Event::Exited(_)) => break,
            _ => std::thread::sleep(std::time::Duration::from_millis(10)),
        }
    }
    assert!(ready);
    drop(chat);
    std::fs::remove_file(script).unwrap();
    let _ = std::fs::remove_dir(dir);
}

#[test]
fn permission_preview_only_becomes_a_change_after_approval_and_completion() {
    let request=PERMISSION.replace(r#""title":"Edit""#,r#""title":"Edit","content":[{"type":"diff","path":"added","oldText":null,"newText":"value"}]"#);
    for decision in [Decision::Allow, Decision::Deny] {
        let mut s = talking();
        let preview = s.handle(&request);
        assert!(matches!(preview.events.last(), Some(Event::Approval(_))));
        s.approve(&string("permit"), decision);
        let events = update(
            &mut s,
            r#"{"sessionUpdate":"tool_call_update","toolCallId":"t","status":"completed"}"#,
        );
        let change = events.iter().find_map(|e| {
            if let Event::Files(files) = e {
                files.first()
            } else {
                None
            }
        });
        if decision == Decision::Allow {
            let file = change.unwrap();
            assert_eq!(file.kind, "add");
            assert_eq!(file.original.as_deref(), Some(""));
            assert_eq!(file.written.as_deref(), Some("value"));
        } else {
            assert!(change.is_none());
        }
    }
}

#[test]
fn absent_capabilities_and_unknown_options_do_not_enable_actions() {
    let mut session = Session::default();
    session.opening(Path::new("."), None);
    session.handle(r#"{"id":1,"result":{"protocolVersion":1,"agentCapabilities":{"load_session":true,"session_capabilities":{"list":{}}}}}"#);
    session.handle(r#"{"id":2,"result":{"sessionId":"s"}}"#);
    assert!(session.list().is_empty());
    assert!(!session.images);
    assert!(session.options.models.is_empty());
    session.ask(input());
    let out=session.handle(r#"{"id":"unknown","method":"session/request_permission","params":{"toolCall":{"title":"Edit"},"options":[{"kind":"new","optionId":"other"}]}}"#);
    assert!(out.send[0].contains("cancelled"));
    assert_eq!(out.events, [Event::ApprovalUnsupported]);
}

#[test]
fn command_line_fields_drive_both_approval_and_tool_activity() {
    use crate::chat::{ApprovalKind, ToolAction};

    for key in ["CommandLine", "command"] {
        let mut s = talking();
        let request = PERMISSION.replace(
            r#""title":"Edit""#,
            &format!(r#""title":"Run","rawInput":{{"{key}":"echo live-test","WaitMsBeforeAsync":3000,"toolSummary":"echo"}}"#),
        );
        let preview = s.handle(&request);
        let [Event::Approval(card)] = &preview.events[..] else {
            panic!()
        };
        assert!(
            matches!(&card.what, ApprovalKind::Command { command, .. } if command == "echo live-test")
        );
        s.approve(&card.id, Decision::Allow);
        let events = update(
            &mut s,
            r#"{"sessionUpdate":"tool_call_update","toolCallId":"t","status":"completed"}"#,
        );
        assert!(
            matches!(events.last(), Some(Event::ToolActivity { action: ToolAction::Command(command), .. }) if command == "echo live-test")
        );
    }
}

#[test]
fn only_windows_drive_paths_lose_the_extra_slash() {
    for path in [
        "/c:/x",
        r"/D:\a b",
        "/home/x",
        "//host/share",
        "/1:/x",
        "/é:/x",
        "/ab:/x",
        "/C:relative",
        "C:/x",
        "relative",
    ] {
        #[cfg(windows)]
        let expected = match path {
            "/c:/x" => "c:/x",
            r"/D:\a b" => r"D:\a b",
            _ => path,
        };
        #[cfg(not(windows))]
        let expected = path;
        let mut tool = updates::Tool::default();
        let item = Json::object([
            ("title", string(format!("File {path}"))),
            (
                "locations",
                Json::Array(vec![Json::object([("path", string(path))])]),
            ),
            (
                "content",
                Json::Array(vec![Json::object([
                    ("type", string("diff")),
                    ("path", string(path)),
                    ("newText", string("after")),
                ])]),
            ),
        ]);
        tool.merge(&item);
        assert_eq!(tool.changes[0].path, expected);
        assert_eq!(tool.detail, expected);
        assert_eq!(tool.title, format!("File {expected}"));
    }
}

#[cfg(windows)]
#[test]
fn preview_and_completion_share_a_drive_path_and_history_title() {
    use crate::chat::ApprovalKind;

    let mut s = talking();
    let request = PERMISSION.replace(
        r#""title":"Edit""#,
        r#""title":"File /C:/a.txt","content":[{"type":"diff","path":"/C:/a.txt","oldText":"before","newText":"preview"}]"#,
    );
    let preview = s.handle(&request);
    let [Event::Approval(card)] = &preview.events[..] else {
        panic!()
    };
    let ApprovalKind::Files { changes, reason } = &card.what else {
        panic!()
    };
    assert_eq!(reason.as_deref(), Some("File C:/a.txt"));
    assert_eq!(changes[0].path, "C:/a.txt");
    s.approve(&card.id, Decision::Allow);
    let events = update(
        &mut s,
        r#"{"sessionUpdate":"tool_call_update","toolCallId":"t","status":"completed","content":[{"type":"diff","path":"C:/a.txt","oldText":"before","newText":"after"}]}"#,
    );
    let Some(Event::Files(files)) = events.last() else {
        panic!()
    };
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, changes[0].path);
    assert_eq!(files[0].written.as_deref(), Some("after"));

    let mut resumed = opening(Some("s"));
    update(
        &mut resumed,
        r#"{"sessionUpdate":"tool_call","title":"File /C:/a.txt"}"#,
    );
    assert!(
        matches!(&resumed.history.past[..], [Past::Step { text, .. }] if text == "File C:/a.txt")
    );
}
