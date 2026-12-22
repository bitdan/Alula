//! 样本来自真实的程序（2026-12-21，Claude Code 2.1.353、codex-cli 0.179.0、agy 1.6.1）：用临时的空
//! 配置，接口指向本机没人监听的端口，或一个返回官方错误格式的假服务。只删了无关的字段。

use super::*;
use crate::chat::{Event, Input, Protocol};

fn json(text: &str) -> Json {
    Json::parse(text).unwrap()
}

/// 一条回答和随后的 `result` 经过协议后的（原因，错误）。
fn claude_turn(answer: &str, result: &str) -> (Option<Cause>, Option<String>) {
    let mut session = crate::claude::Session::default();
    session.ask(vec![Input::Text("hi".into())]);
    let answer = format!(
        r#"{{"type":"assistant","parent_tool_use_id":null,"is_api_error_message":true,{answer}}}"#
    );
    assert!(session.handle(&answer).events.is_empty());
    let result = format!(r#"{{"type":"result","subtype":"success","is_error":true,{result}}}"#);
    match &session.handle(&result).events[..] {
        [Event::Cause(cause), Event::TurnDone { error, .. }] => (Some(*cause), error.clone()),
        [Event::TurnDone { error, .. }] => (None, error.clone()),
        events => panic!("{events:?}"),
    }
}

#[test]
fn claude_failures_are_told_apart() {
    let api = r#""terminal_reason":"api_error""#;
    let cases = [
        (
            Some(Cause::SignIn),
            r#""error":"authentication_failed","api_error":"no_credential""#,
            r#""api_error_status":null,"api_error":"no_credential","result":"Not logged in · Please run /login""#,
        ),
        (
            Some(Cause::SignIn),
            r#""error":"authentication_failed","api_error_status":401,"api_error_type":"authentication_error""#,
            r#""api_error_status":401,"api_error_type":"authentication_error","result":"Invalid API key · Fix external API key""#,
        ),
        (
            Some(Cause::Network),
            r#""error":"server_error","api_error":"connection_failed","api_error_params":{"connection":"network","connection_code":"ECONNREFUSED"}"#,
            r#""api_error_status":null,"api_error":"connection_failed","result":"API Error: Connection refused — a firewall or proxy may be blocking it (ECONNREFUSED)""#,
        ),
        (
            Some(Cause::Forbidden),
            r#""error":"authentication_failed","api_error_status":403,"api_error":"request_forbidden","api_error_type":"permission_error""#,
            r#""api_error_status":403,"api_error":"request_forbidden","api_error_type":"permission_error","result":"API Error: 403 Your account does not have access to this model.""#,
        ),
        (
            Some(Cause::Model),
            r#""error":"model_not_found","api_error_status":404,"api_error_type":"not_found_error""#,
            r#""api_error_status":404,"api_error_type":"not_found_error","result":"There's an issue with the selected model (claude-opus-5). It may not exist or you may not have access to it.""#,
        ),
        (
            Some(Cause::Quota),
            r#""error":"billing_error","api_error_status":400,"api_error_type":"invalid_request_error""#,
            r#""api_error_status":400,"api_error_type":"invalid_request_error","result":"Credit balance is too low""#,
        ),
        (
            Some(Cause::Context),
            r#""error":"invalid_request","api_error_status":400,"api_error_params":{"context_full":"single_exchange"},"api_error_type":"invalid_request_error""#,
            r#""terminal_reason":"prompt_too_long","api_error_status":400,"api_error_type":"invalid_request_error","result":"Prompt is too long · the request is ~215000 tokens (limit 200000)""#,
        ),
        (
            Some(Cause::Busy),
            r#""error":"rate_limit","api_error_status":429,"api_error_type":"rate_limit_error""#,
            r#""api_error_status":429,"api_error_type":"rate_limit_error","result":"API Error: Request rejected (429) · This request would exceed your account's rate limit. Please try again later.""#,
        ),
        (
            Some(Cause::Busy),
            r#""error":"server_error","api_error_status":529,"api_error_type":"overloaded_error""#,
            r#""api_error_status":529,"api_error_type":"overloaded_error","result":"API Error: 529 Overloaded.""#,
        ),
        (
            Some(Cause::Busy),
            r#""error":"server_error","api_error_status":502"#,
            r#""api_error_status":502,"result":"API Error: 502 Bad Gateway.""#,
        ),
        // 订阅的额度用完：没有真实触发，句子取自程序里的文案。
        (
            Some(Cause::Quota),
            r#""error":"rate_limit","api_error_status":429,"message":{"content":[{"type":"text","text":"You've hit your session limit · resets 3pm"}]}"#,
            r#""api_error_status":429,"result":"You've hit your session limit · resets 3pm""#,
        ),
        // 认不出的不猜。
        (
            None,
            r#""error":"unknown""#,
            r#""api_error_status":null,"result":"Something odd happened""#,
        ),
    ];
    for (want, answer, result) in cases {
        let (cause, error) = claude_turn(answer, &format!("{api},{result}"));
        assert_eq!(cause, want, "{result}");
        assert!(error.is_some_and(|e| !e.is_empty()));
    }
}

#[test]
fn claude_without_the_new_fields_is_read_from_the_fixed_sentences() {
    let too_long = json(r#"{"type":"result","is_error":true,"result":"Prompt is too long"}"#);
    assert_eq!(claude(&too_long), Some(Cause::Context));
    let quoted = json(r#"{"type":"result","is_error":true,"result":"Why: Prompt is too long?"}"#);
    assert_eq!(claude(&quoted), None);
}

#[test]
fn a_failing_sub_agent_does_not_explain_the_main_answer() {
    let mut session = crate::claude::Session::default();
    session.ask(vec![Input::Text("hi".into())]);
    session
        .handle(r#"{"type":"assistant","parent_tool_use_id":"toolu_1","error":"billing_error"}"#);
    let done = session.handle(r#"{"type":"result","is_error":true,"result":"odd"}"#);
    assert!(matches!(&done.events[..], [Event::TurnDone { .. }]));
    // 上一轮的原因也不带到下一轮。
    session.handle(r#"{"type":"assistant","error":"billing_error"}"#);
    session.handle(r#"{"type":"result","is_error":false,"result":"ok"}"#);
    let done = session.handle(r#"{"type":"result","is_error":true,"result":"odd"}"#);
    assert!(matches!(&done.events[..], [Event::TurnDone { .. }]));
}

#[test]
fn claude_retries_say_when_there_is_no_connection() {
    let mut session = crate::claude::Session::default();
    let retry = |status: &str| {
        format!(
            r#"{{"type":"system","subtype":"api_retry","attempt":1,"max_retries":2,"retry_delay_ms":505,"error_status":{status},"error":"unknown"}}"#
        )
    };
    let events = session.handle(&retry("null")).events;
    assert!(matches!(
        events[..],
        [Event::Cause(Cause::Network), Event::Retrying(_)]
    ));
    let events = session.handle(&retry("502")).events;
    assert!(matches!(
        events[..],
        [Event::Cause(Cause::Busy), Event::Retrying(_)]
    ));
}

#[test]
fn codex_failures_are_told_apart() {
    let cases = [
        (
            Some(Cause::SignIn),
            r#"{"message":"unexpected status 401 Unauthorized: Incorrect API key provided: sk-abc12345678901234567890., url: http://127.0.0.1:18977/o401/responses","codexErrorInfo":{"httpConnectionFailed":{"httpStatusCode":401}},"additionalDetails":null}"#,
        ),
        (
            Some(Cause::Network),
            r#"{"message":"Reconnecting... waiting for network","codexErrorInfo":{"responseStreamDisconnected":{"httpStatusCode":null}},"additionalDetails":"Connection failed: error sending request"}"#,
        ),
        (
            Some(Cause::Forbidden),
            r#"{"message":"unexpected status 403 Forbidden: Country, region, or territory not supported","codexErrorInfo":{"httpConnectionFailed":{"httpStatusCode":403}}}"#,
        ),
        (
            Some(Cause::Model),
            r#"{"message":"The model `nope` does not exist or you do not have access to it.","codexErrorInfo":"modelNotFound","additionalDetails":null}"#,
        ),
        // 用 ChatGPT 登录、选了它不给的模型；归在 `other`，只有这句话。
        (
            Some(Cause::Model),
            r#"{"message":"{\"detail\":\"The 'nope' model is not supported when using Codex with a ChatGPT account.\"}","codexErrorInfo":"other"}"#,
        ),
        (
            Some(Cause::Context),
            r#"{"message":"Codex ran out of room in the model's context window. Start a new thread or clear earlier history before retrying.","codexErrorInfo":"contextWindowExceeded"}"#,
        ),
        (
            Some(Cause::Quota),
            r#"{"message":"Quota exceeded. Check your plan and billing details.","codexErrorInfo":"usageLimitExceeded"}"#,
        ),
        (
            Some(Cause::Busy),
            r#"{"message":"unexpected status 502 Bad Gateway: bad gateway","codexErrorInfo":{"httpConnectionFailed":{"httpStatusCode":502}}}"#,
        ),
        // 登录过期：没有真实触发，句子取自程序。
        (
            Some(Cause::SignIn),
            r#"{"message":"Your access token could not be refreshed because your refresh token has expired. Please log out and sign in again.","codexErrorInfo":"other"}"#,
        ),
        // 环境变量没设，不是登录问题：原文已经说清楚了。
        (
            None,
            r#"{"message":"Missing environment variable: `PKEY`.","codexErrorInfo":"other","additionalDetails":null}"#,
        ),
        // 404 可能是接口地址写错，不能当成模型不存在。
        (
            None,
            r#"{"message":"unexpected status 404 Not Found","codexErrorInfo":{"httpConnectionFailed":{"httpStatusCode":404}}}"#,
        ),
    ];
    for (want, error) in cases {
        assert_eq!(codex(&json(error)), want, "{error}");
    }
}

#[test]
fn codex_says_the_cause_right_before_each_error() {
    let mut session = crate::codex::Session::default();
    let error = r#"{"message":"m","codexErrorInfo":"usageLimitExceeded","additionalDetails":null}"#;
    let quota = Event::Cause(Cause::Quota);
    let said = session.handle(&format!(
        r#"{{"method":"error","params":{{"error":{error},"willRetry":false}}}}"#
    ));
    assert_eq!(said.events, [quota.clone(), Event::Error("m".into())]);
    let done = session.handle(&format!(
        r#"{{"method":"turn/completed","params":{{"turn":{{"id":"t","status":"failed","error":{error}}}}}}}"#
    ));
    assert_eq!(done.events[0], quota);
    assert!(matches!(&done.events[1], Event::TurnDone { error: Some(e), .. } if e == "m"));
}

#[test]
fn antigravity_failures_are_told_apart() {
    let cases = [
        (
            Some(Cause::SignIn),
            r#"request failed (code 401): {"error":{"type":"invalid_request_error","code":"invalid_api_key","message":"Incorrect API key provided: sk-abc12345678901234567890.","param":null}}"#,
        ),
        (
            Some(Cause::Forbidden),
            r#"request failed (code 403): {"error":{"type":"x","code":"unsupported_country_region_territory","message":"Country, region, or territory not supported","param":null}}"#,
        ),
        (
            Some(Cause::Model),
            r#"request failed (code 404): {"error":{"type":"invalid_request_error","code":"model_not_found","message":"The model `nope` does not exist or you do not have access to it.","param":null}}"#,
        ),
        (
            Some(Cause::Context),
            r#"request failed (code 400): {"error":{"type":"invalid_request_error","code":"context_length_exceeded","message":"Your input exceeds the context window of this model.","param":null}}"#,
        ),
        // 没有人监听的端口、502、额度用完：先静默重试两分多钟才说。
        (
            Some(Cause::Network),
            "There was a network issue connecting to the server, please try again.",
        ),
        (
            Some(Cause::Busy),
            "request failed (code 502): HTML response: bad gateway",
        ),
        (
            Some(Cause::Quota),
            r#"request failed (code 429): {"error":{"type":"insufficient_quota","code":"insufficient_quota","message":"You exceeded your current quota, please check your plan and billing details.","param":null}}"#,
        ),
        (
            Some(Cause::Model),
            "Your account does not have access to this model.",
        ),
        // 下面几种没有真实触发：Gemini 接口文档里的错误格式，和程序里的句子。
        (
            Some(Cause::Busy),
            r#"request failed (code 429): {"error":{"code":429,"message":"Resource has been exhausted (e.g. check quota).","status":"RESOURCE_EXHAUSTED"}}"#,
        ),
        (
            Some(Cause::Model),
            r#"request failed (code 404): {"error":{"code":404,"message":"models/nope is not found for API version v1beta","status":"NOT_FOUND"}}"#,
        ),
        (
            Some(Cause::Quota),
            "agent executor error: individual quota reached",
        ),
        // 程序自己的错误（真实触发：假模型的窗口填得太小）。
        (
            None,
            "agent executor error: generating and executing: serializing trajectory: maxMessageTokens must be positive, got 0",
        ),
    ];
    for (want, error) in cases {
        assert_eq!(antigravity(error), want, "{error}");
    }
}

#[test]
fn secrets_are_hidden_and_the_rest_is_kept() {
    let cases = [
        (
            "Incorrect API key provided: sk-abc12345678901234567890., url: http://127.0.0.1:1/v1",
            "Incorrect API key provided: sk-***, url: http://127.0.0.1:1/v1",
        ),
        (
            r#"{"apiKey":"abcdef","model":"m1"}"#,
            r#"{"apiKey":"***","model":"m1"}"#,
        ),
        (
            "Authorization: Bearer abc.def-123, retry",
            "Authorization: Bearer ***, retry",
        ),
        (
            "proxy http://me:pa55@10.0.0.1:7890/x refused",
            "proxy http://***@10.0.0.1:7890/x refused",
        ),
        (
            "GET https://x.dev/v1/models?key=AIzaSyA1234567890&alt=json",
            "GET https://x.dev/v1/models?key=***&alt=json",
        ),
        ("bad token: 9f8e7d6c5b4a", "bad token: ***"),
    ];
    for (raw, want) in cases {
        assert_eq!(redact(raw), want);
        assert_eq!(redact(want), want, "再处理一次也不变");
    }
    for plain in [
        "Invalid token: expired",
        "prompt is too long: 215000 tokens > 200000 maximum",
        "连不上：C:\\Users\\a\\codex.cmd — 找不到「key」",
        "invalid x-api-key",
        r#"{"code":"invalid_api_key","message":"no"}"#,
        "http://127.0.0.1:18977/o401/responses",
    ] {
        assert_eq!(redact(plain), plain);
    }
}
