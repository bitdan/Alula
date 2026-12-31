//! 进程内 MCP 的握手、调用和取消。

use super::*;
use crate::chat::{Backend, Capability, Chat, HostTool};

fn tools() -> Vec<HostTool> {
    vec![HostTool {
        name: "delegate".into(),
        description: "交给执行者".into(),
        schema: json(r#"{"type":"object"}"#),
    }]
}

fn json(line: &str) -> Json {
    Json::parse(line).unwrap()
}

fn session() -> Session {
    let mut s = Session::default();
    s.set_host_tools(tools());
    s
}

fn message(s: &mut Session, control: &str, rpc: &str) -> Handled {
    s.handle(&format!(r#"{{"type":"control_request","request_id":"{control}","request":{{"subtype":"mcp_message","server_name":"alula","message":{rpc}}}}}"#))
}

fn response(line: &str, control: &str) -> Json {
    let line = json(line);
    assert_eq!(field(&line, "type"), "control_response");
    let outer = line.get("response").unwrap();
    assert_eq!(field(outer, "request_id"), control);
    assert_eq!(field(outer, "subtype"), "success");
    let rpc = outer.get("response").unwrap().get("mcp_response").unwrap();
    assert_eq!(field(rpc, "jsonrpc"), "2.0");
    rpc.clone()
}

fn immediate(s: &mut Session, rpc: &str) -> Json {
    let out = message(s, "req", rpc);
    assert!(out.events.is_empty());
    assert_eq!(out.send.len(), 1);
    response(&out.send[0], "req")
}

#[test]
fn only_claude_supports_host_tools() {
    assert!(Backend::Claude.supports(Capability::HostTools));
    for backend in [Backend::Codex, Backend::Antigravity] {
        assert!(!backend.supports(Capability::HostTools));
        let started = Chat::start_with_tools(
            backend,
            Path::new("."),
            &Settings::default(),
            None,
            None,
            tools(),
            None,
            false,
            || {},
        );
        assert_eq!(started.unwrap_err().kind(), std::io::ErrorKind::Unsupported);
    }
}

#[test]
fn registration_is_optional() {
    let mut args = ARGS.to_vec();
    add_host_args(&mut args, &[], Some("trees"));
    assert_eq!(args, ARGS);
    let cwd = Path::new(".");
    assert_eq!(
        Session::default().opening(cwd, None),
        [
            r#"{"request":{"subtype":"initialize"},"request_id":"winc-init","type":"control_request"}"#
        ]
    );
    args.extend(["--resume", "history"]);
    add_host_args(&mut args, &tools(), Some("my trees"));
    assert!(!args.contains(&"--strict-mcp-config"));
    assert_eq!(
        &args[ARGS.len()..args.len() - 1],
        [
            "--resume",
            "history",
            "--add-dir",
            "my trees",
            "--mcp-config"
        ]
    );
    assert_eq!(
        json(args.last().unwrap()),
        json(r#"{"mcpServers":{"alula":{"type":"sdk","name":"alula"}}}"#)
    );
    let mut s = session();
    let opening = json(&s.opening(cwd, Some("history"))[0]);
    assert_eq!(
        opening.get("request"),
        Some(&json(
            r#"{"subtype":"initialize","sdkMcpServers":["alula"]}"#
        ))
    );

    let init = immediate(
        &mut s,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
    );
    assert_eq!(
        init,
        json(&format!(
            r#"{{"jsonrpc":"2.0","id":1,"result":{{"protocolVersion":"2025-06-18","instructions":"delegate: 交给执行者","capabilities":{{"tools":{{}}}},"serverInfo":{{"name":"alula","version":"{}"}}}}}}"#,
            winc_version::VERSION
        ))
    );
    assert_eq!(
        immediate(&mut s, r#"{"method":"notifications/initialized"}"#),
        json(r#"{"jsonrpc":"2.0","id":0,"result":{}}"#)
    );
    assert_eq!(
        immediate(&mut s, r#"{"id":"list","method":"tools/list"}"#),
        json(
            r#"{"jsonrpc":"2.0","id":"list","result":{"tools":[{"name":"delegate","description":"交给执行者","inputSchema":{"type":"object"},"_meta":{"anthropic/alwaysLoad":true}}]}}"#
        )
    );
    assert_eq!(s.handle(r#"{"type":"control_response","response":{"subtype":"success","request_id":"winc-init","response":{"current_permission_mode":"default"}}}"#).events,[Event::Mode("default".into())]);
}

fn call(s: &mut Session, key: &str, rpc: &str) -> Json {
    let out = message(
        s,
        key,
        &format!(
            r#"{{"jsonrpc":"2.0","id":{rpc},"method":"tools/call","params":{{"name":"delegate","arguments":{{"task":"test"}},"_meta":{{"progressToken":2}}}}}}"#
        ),
    );
    let id = Json::String(key.into());
    assert!(out.send.is_empty());
    assert_eq!(
        out.events,
        [Event::HostToolCall {
            id: id.clone(),
            name: "delegate".into(),
            arguments: json(r#"{"task":"test"}"#)
        }]
    );
    id
}

#[test]
fn calls_are_answered_once_in_any_order() {
    let mut s = session();
    let a = call(&mut s, "a", "2");
    let b = call(&mut s, "b", r#""2""#);
    let failed = s.answer_tool(&b, Err("拒绝".into())).unwrap();
    assert_eq!(
        response(&failed, "b"),
        json(
            r#"{"jsonrpc":"2.0","id":"2","result":{"content":[{"type":"text","text":"拒绝"}],"isError":true}}"#
        )
    );
    assert!(s.answer_tool(&b, Ok(String::new())).is_none());
    let ok = s.answer_tool(&a, Ok("完成".into())).unwrap();
    assert_eq!(
        response(&ok, "a"),
        json(r#"{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"完成"}]}}"#)
    );
}

#[test]
fn cancellation_uses_the_right_id() {
    let mut s = session();
    let a = call(&mut s, "a", "2");
    let b = call(&mut s, "b", "3");
    let out = message(
        &mut s,
        "cancel",
        r#"{"method":"notifications/cancelled","params":{"requestId":3}}"#,
    );
    assert_eq!(out.events, [Event::Resolved(b.clone())]);
    assert_eq!(out.send.len(), 2);
    let cancelled = response(&out.send[0], "b");
    assert_eq!(cancelled.get("id"), Some(&Json::Number(3.0)));
    assert!(cancelled.get("error").is_some());
    assert_eq!(
        response(&out.send[1], "cancel"),
        json(r#"{"jsonrpc":"2.0","id":0,"result":{}}"#)
    );
    let out = s.handle(r#"{"type":"control_cancel_request","request_id":"a"}"#);
    assert!(out.send.is_empty());
    assert_eq!(out.events, [Event::Resolved(a.clone())]);
    for id in [a, b] {
        assert!(s.answer_tool(&id, Ok(String::new())).is_none());
    }
}

#[test]
fn late_answers_are_discarded() {
    let mut s = session();
    s.ask(Vec::new());
    let id = call(&mut s, "a", "2");
    s.interrupt();
    assert!(s.answer_tool(&id, Ok(String::new())).is_none());
    s.handle(r#"{"type":"result"}"#);
    let id = call(&mut s, "b", "2");
    s.clear_tool_calls();
    assert!(s.answer_tool(&id, Ok(String::new())).is_none());
}

#[test]
fn invalid_requests_always_get_a_reply() {
    let mut s = session();
    for (rpc, code) in [
        ("null", -32600),
        (
            r#"{"method":"tools/call","params":{"name":"delegate"}}"#,
            -32600,
        ),
        (
            r#"{"id":2,"method":"tools/call","params":{"name":"unknown"}}"#,
            -32602,
        ),
        (
            r#"{"id":2,"method":"tools/call","params":{"name":"delegate","arguments":[]}}"#,
            -32602,
        ),
        (r#"{"id":3,"method":"other"}"#, -32601),
    ] {
        assert_eq!(
            immediate(&mut s, rpc).get("error").unwrap().get("code"),
            Some(&Json::Number(code.into()))
        );
    }
    let request = r#"{"type":"control_request","request_id":"r","request":{"subtype":"mcp_message","server_name":"alula","message":{"id":2,"method":"tools/list"}}}"#;
    for out in [
        Session::default().handle(request),
        s.handle(&request.replace("alula", "other")),
    ] {
        assert!(out.events.is_empty());
        assert_eq!(
            field(json(&out.send[0]).get("response").unwrap(), "subtype"),
            "error"
        );
    }
}

#[test]
fn only_registered_tools_skip_approval_and_steps() {
    for (name, own) in [
        ("mcp__alula__delegate", true),
        ("mcp__alula__unknown", false),
        ("mcp__alula_other__delegate", false),
    ] {
        let mut s = session();
        let out = s.handle(&format!(r#"{{"type":"control_request","request_id":"a","request":{{"subtype":"can_use_tool","tool_name":"{name}","input":{{"x":2}},"permission_suggestions":[{{}}]}}}}"#));
        if own {
            assert!(out.events.is_empty());
            assert_eq!(
                json(&out.send[0]).get("response").unwrap().get("response"),
                Some(&json(r#"{"behavior":"allow","updatedInput":{"x":2}}"#))
            );
        } else {
            assert!(matches!(out.events.as_slice(), [Event::Approval(_)]));
            assert!(out.send.is_empty());
        }
        let start = s.handle(&format!(r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"t","name":"{name}","input":{{}}}}]}}}}"#));
        assert!(start.events.is_empty());
        let done = s.handle(r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t","content":"ok"}]}}"#);
        if own {
            assert!(done.events.is_empty());
        } else {
            assert!(matches!(done.events.as_slice(), [Event::Step { .. }]));
        }
    }
}

/// 没在回答时打断、主回答结束，都不能丢掉后台子代理还在等的调用。
#[test]
fn calls_outside_the_turn_stay_open() {
    let mut s = session();
    let id = call(&mut s, "a", "2");
    assert!(s.interrupt().is_empty());
    s.handle(r#"{"type":"result"}"#);
    assert!(s.answer_tool(&id, Ok(String::new())).is_some());
}

#[test]
fn suggestions_are_opt_in_and_not_answers() {
    let mut s = Session::default();
    let suggestion = r#"{"type":"prompt_suggestion","suggestion":"Explain the tests"}"#;
    assert!(s.handle(suggestion).events.is_empty());
    s.enable_suggestions();
    assert!(s.opening(Path::new("."), None)[0].contains("promptSuggestions"));
    s.ask(vec![Input::Text("hello".into())]);
    assert!(s.handle(suggestion).events.is_empty());
    s.handle(r#"{"type":"result","subtype":"success"}"#);
    assert_eq!(
        s.handle(suggestion).events,
        [Event::Suggestion("Explain the tests".into())]
    );
}
