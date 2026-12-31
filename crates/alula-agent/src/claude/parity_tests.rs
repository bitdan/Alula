//! 图片、压缩、批准计划、提示、MCP 要输入和收回请求。消息取自 Claude Code 2.1.346 的真实对话，
//! 去掉了用不到的字段。

use super::*;

fn events(s: &mut Session, lines: &[&str]) -> Vec<Event> {
    lines.iter().flat_map(|l| s.handle(l).events).collect()
}

/// 本端答复的 `response.response`。
fn answered_with(lines: &[String]) -> Json {
    let [line] = lines else { panic!("{lines:?}") };
    let line = Json::parse(line).unwrap();
    let response = line.get("response").and_then(|r| r.get("response"));
    response.unwrap().clone()
}

const PLAN: &str = r#"{"type":"control_request","request_id":"p1","request":{"subtype":"can_use_tool","tool_name":"ExitPlanMode","display_name":"ExitPlanMode","input":{"plan":"Create hello.txt.\n","planFilePath":"C:\\x.md"},"tool_use_id":"t9","requires_user_interaction":true}}"#;

#[test]
fn images_go_as_blocks_before_the_text() {
    let dir = std::env::temp_dir().join(format!("alula-agent-images-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (png, bmp) = (dir.join("a.png"), dir.join("b.png"));
    std::fs::write(&png, b"\x89PNG\r\n\x1a\n").unwrap();
    std::fs::write(&bmp, b"BM not a png").unwrap();
    let mut s = Session::default();
    let sent = s.ask(vec![
        Input::Text("看图".into()),
        Input::Image(png),
        Input::Image(bmp),
    ]);
    let _ = std::fs::remove_dir_all(&dir);
    let line = Json::parse(&sent[0]).unwrap();
    let [image, text] = blocks(&line) else {
        panic!("{sent:?}");
    };
    let source = image.get("source").unwrap();
    assert_eq!(field(source, "media_type"), "image/png");
    assert_eq!(field(source, "data"), "iVBORw0KGgo=");
    // 发不了的那张也有路径，Claude 可以自己读。
    let text = field(text, "text");
    assert!(text.starts_with("看图") && text.contains("a.png") && text.contains("b.png"));
}

#[test]
fn compaction_is_its_own_turn_and_is_reported_once() {
    let mut s = Session::default();
    let sent = s.compact_context().unwrap();
    assert!(sent.contains(r#""text":"/compact""#), "{sent}");
    assert!(s.compact_context().is_none(), "正在压缩");
    let seen = events(
        &mut s,
        &[
            r#"{"type":"system","subtype":"status","status":"compacting"}"#,
            r#"{"type":"system","subtype":"status","status":null,"compact_result":"success"}"#,
            r#"{"type":"system","subtype":"compact_boundary","compact_metadata":{"trigger":"manual","pre_tokens":30}}"#,
        ],
    );
    assert_eq!(seen, [Event::Compaction(false), Event::Compaction(true)]);

    let failed = events(
        &mut s,
        &[
            r#"{"type":"system","subtype":"status","status":null,"compact_result":"failed","compact_error":"Error during compaction: x"}"#,
        ],
    );
    assert_eq!(failed, [Event::Error("Error during compaction: x".into())]);
    // 旧版本只有这一条。
    let old = events(
        &mut s,
        &[r#"{"type":"system","subtype":"compact_boundary"}"#],
    );
    assert_eq!(old, [Event::Compaction(true)]);
}

#[test]
fn a_plan_is_shown_and_waits_for_approval() {
    let mut s = Session::default();
    s.ask(vec![Input::Text("plan".into())]);
    let seen = events(&mut s, &[PLAN]);
    let [
        Event::Proposal { text, done, .. },
        Event::Approval(approval),
    ] = &seen[..]
    else {
        panic!("{seen:?}");
    };
    assert_eq!((text.as_str(), *done), ("Create hello.txt.", true));
    assert_eq!(approval.what, ApprovalKind::Plan);

    let reply = answered_with(&s.approve(&approval.id, Decision::AllowAndRemember));
    assert_eq!(field(&reply, "behavior"), "allow");
    let rules = reply.get("updatedPermissions").and_then(Json::as_array);
    assert_eq!(field(&rules.unwrap()[0], "mode"), "acceptEdits");
    assert!(
        s.approve(&approval.id, Decision::Allow).is_empty(),
        "答复过了"
    );

    // 逐个审批：不改权限。修改意见作为拒绝的理由。
    events(&mut s, &[PLAN]);
    let reply = answered_with(&s.approve(&approval.id, Decision::Allow));
    assert!(reply.get("updatedPermissions").is_none());
    events(&mut s, &[PLAN]);
    let reply = answered_with(&s.refuse(&approval.id, "写成一行"));
    assert_eq!(field(&reply, "behavior"), "deny");
    let message = field(&reply, "message");
    assert!(message.ends_with("the user said:\n写成一行"), "{message}");
}

#[test]
fn the_plan_file_wins_over_the_text_in_the_request() {
    let shown = |file: &Path| {
        let input = Json::object([
            ("plan", Json::String("old".into())),
            ("planFilePath", Json::String(file.display().to_string())),
        ]);
        let mut out = Handled::default();
        Session::default().plan_ready(Json::String("p".into()), input, &mut out);
        match &out.events[0] {
            Event::Proposal { text, .. } => text.clone(),
            other => panic!("{other:?}"),
        }
    };
    let plans = crate::lock::lock_dir().unwrap().with_file_name("plans");
    assert_eq!(shown(&plans.join("winc-no-such-plan.md")), "old");
    // 别处的文件不读。
    let other = std::env::temp_dir().join(format!("alula-agent-plan-{}.md", std::process::id()));
    std::fs::write(&other, "new").unwrap();
    assert_eq!(shown(&other), "old");
    let _ = std::fs::remove_file(&other);
}

#[test]
fn leaving_plan_mode_is_not_a_tool_block() {
    let mut s = Session::default();
    let seen = events(
        &mut s,
        &[
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t9","name":"ExitPlanMode","input":{"plan":"x"}}]}}"#,
            r#"{"type":"system","subtype":"status","status":null,"permissionMode":"acceptEdits"}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t9","content":"User has approved your plan."}]}}"#,
        ],
    );
    assert_eq!(seen, [Event::ModeChanged("acceptEdits".into())]);
}

#[test]
fn the_plan_file_is_not_a_change_of_the_project() {
    let plans = crate::lock::lock_dir().unwrap().with_file_name("plans");
    let input = |path: &Path| {
        Json::object([
            ("file_path", Json::String(path.display().to_string())),
            ("content", Json::String("x".into())),
        ])
    };
    let done = || Done {
        ok: true,
        output: String::new(),
        result: None,
    };
    let plan = tool_done("Write", &input(&plans.join("a.md")), done());
    assert!(matches!(plan, Event::Step { .. }), "{plan:?}");
    let other = tool_done("Write", &input(Path::new("F:/w/plans/a.md")), done());
    assert!(matches!(other, Event::Files(_)), "{other:?}");
}

#[test]
fn an_interrupted_turn_takes_its_requests_back() {
    let mut s = Session::default();
    s.ask(vec![Input::Text("write".into())]);
    events(&mut s, &[PLAN]);
    s.interrupt();
    let seen = events(
        &mut s,
        &[
            r#"{"type":"control_cancel_request","request_id":"p1"}"#,
            r#"{"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_tools"}"#,
        ],
    );
    let stopped = Event::TurnDone {
        status: "interrupted".into(),
        error: None,
    };
    let id = Json::String("p1".into());
    assert_eq!(seen, [Event::Resolved(id.clone()), stopped]);
    assert!(s.approve(&id, Decision::Allow).is_empty());
    assert!(s.refuse(&id, "x").is_empty());

    // 打断过的不影响下一轮：真的出错还是出错。
    s.ask(vec![Input::Text("again".into())]);
    let failed = events(
        &mut s,
        &[r#"{"type":"result","subtype":"error_max_turns","is_error":true}"#],
    );
    assert!(matches!(&failed[0], Event::TurnDone { status, .. } if status == "failed"));
}

#[test]
fn retries_limits_and_failed_servers_are_reported_once() {
    let mut s = Session::default();
    s.ask(vec![Input::Text("hi".into())]);
    let retry = r#"{"type":"system","subtype":"api_retry","attempt":1,"max_retries":10,"retry_delay_ms":601,"error_status":529,"error":"overloaded"}"#;
    assert_eq!(
        events(&mut s, &[retry]),
        [
            Event::Cause(crate::failure::Cause::Busy),
            Event::Retrying("overloaded (529) 1/10".into())
        ]
    );

    let init = r#"{"type":"system","subtype":"init","model":"m","mcp_servers":[{"name":"broken","status":"failed"},{"name":"ok","status":"connected"}]}"#;
    let failed = Event::McpStartupFailed("broken".into());
    let seen = events(&mut s, &[init, init]);
    assert_eq!(seen.iter().filter(|e| **e == failed).count(), 1);
    assert_eq!(seen.len(), 3, "{seen:?}");

    let limit = |status: &str| {
        format!(
            r#"{{"type":"rate_limit_event","rate_limit_info":{{"status":"{status}","resetsAt":1797512400,"rateLimitType":"seven_day","utilization":0.78,"surpassedThreshold":0.75}}}}"#
        )
    };
    let warning = limit("allowed_warning");
    let seen = events(&mut s, &[&limit("allowed"), &warning, &warning]);
    let wanted = crate::chat::RateLimit {
        window: "seven_day".into(),
        used: Some(0.78),
        resets: Some(1_797_512_400),
        rejected: false,
    };
    let quota = Event::Quota(vec![wanted.clone()]);
    assert_eq!(
        seen,
        [
            quota.clone(),
            quota.clone(),
            Event::RateLimit(wanted),
            quota
        ]
    );
    let rejected = events(&mut s, &[&limit("rejected")]);
    assert!(
        matches!(rejected.as_slice(), [Event::Quota(q), Event::RateLimit(l)] if l.rejected && q.as_slice() == std::slice::from_ref(l))
    );
}

#[test]
fn warnings_from_before_the_session_starts_are_left_out() {
    let warning = r#"{"type":"system","subtype":"informational","content":"Git Bash wasn't found","level":"warning"}"#;
    let hook = r#"{"type":"system","subtype":"hook_response","hook_name":"PreToolUse:Write","output":"","stderr":"boom\nline 2","exit_code":1,"outcome":"error"}"#;
    let mut s = Session::default();
    // 打开后马上提问时，启动时的警告在提问之后才到。
    s.ask(vec![Input::Text("hi".into())]);
    assert!(events(&mut s, &[warning, hook]).is_empty(), "启动时");
    s.handle(r#"{"type":"system","subtype":"init","model":"m"}"#);
    assert_eq!(
        events(&mut s, &[warning, hook, hook]),
        [
            Event::Hint("Git Bash wasn't found".into()),
            Event::Hint("PreToolUse:Write: boom line 2".into())
        ]
    );
}

#[test]
fn mcp_forms_use_the_question_card_in_their_own_order() {
    let ask = r#"{"type":"control_request","request_id":"e1","request":{"subtype":"elicitation","mcp_server_name":"asker","message":"Need a name","mode":"form","requested_schema":{"type":"object","properties":{"name":{"type":"string","title":"Name"},"color":{"type":"string","enum":["red","blue"]}},"required":["name"]},"property_order":["name","color"]}}"#;
    let mut s = Session::default();
    let seen = events(&mut s, &[ask]);
    let [Event::Question(question)] = &seen[..] else {
        panic!("{seen:?}");
    };
    let keys: Vec<&str> = question.items.iter().map(|q| q.key.as_str()).collect();
    assert_eq!(keys, ["name", "color"]);
    let answers = vec![vec!["winc".to_owned()], vec!["blue".to_owned()]];
    let reply = answered_with(&s.answer(&question.id, Some(answers)));
    assert_eq!(field(&reply, "action"), "accept");
    let content = reply.get("content").unwrap();
    assert_eq!(field(content, "name"), "winc");
    assert_eq!(field(content, "color"), "blue");

    events(&mut s, &[ask]);
    let skipped = answered_with(&s.answer(&question.id, None));
    assert_eq!(field(&skipped, "action"), "cancel");
    assert!(s.answer(&question.id, None).is_empty(), "答复过了");

    // 网址方式卡片表达不了。
    let url = r#"{"type":"control_request","request_id":"e2","request":{"subtype":"elicitation","mcp_server_name":"a","message":"m","mode":"url","url":"https://x"}}"#;
    let refused = s.handle(url);
    assert_eq!(refused.events, [Event::ElicitationUnsupported]);
    assert_eq!(field(&answered_with(&refused.send), "action"), "decline");
}

#[test]
fn history_leaves_out_summaries_and_interruptions() {
    let summary = r#"{"type":"user","isCompactSummary":true,"message":{"role":"user","content":"This session is being continued"}}"#;
    let stopped = r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user for tool use]"}]}}"#;
    for line in [summary, stopped] {
        assert_eq!(user_text(&Json::parse(line).unwrap()), None);
    }
}

/// 真实的 Claude：看图、规划、按意见改计划、批准后自动改文件、压缩。
#[test]
#[ignore = "需要本机的 claude，会用少量额度"]
fn claude_sees_images_and_works_from_an_approved_plan() {
    use crate::chat::{Backend, Chat};
    use std::time::{Duration, Instant};

    let dir = std::env::temp_dir().join(format!("alula-agent-live-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // 临时目录可能是 `ADMINI~1` 这样的短路径，Claude 会当成工作目录以外的。
    let dir = winc_config::files::canonicalize(&dir).unwrap();
    // 16×16 的纯红色图片。
    let red = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 16, 0, 0, 0, 16, 8,
        2, 0, 0, 0, 144, 145, 104, 54, 0, 0, 0, 23, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192,
        64, 18, 34, 77, 245, 168, 134, 81, 13, 67, 74, 3, 0, 144, 249, 255, 1, 249, 225, 250, 120,
        0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    let image = dir.join("picture.png");
    std::fs::write(&image, red).unwrap();
    let settings = Settings {
        model: Some("haiku".into()),
        ..Default::default()
    };
    let chat = Chat::start(Backend::Claude, &dir, &settings, None, None, || {}).unwrap();
    // 一直收到这一轮结束；`act` 处理途中的事件。
    let turn = |act: &mut dyn FnMut(&Event)| {
        let deadline = Instant::now() + Duration::from_secs(180);
        while Instant::now() < deadline {
            match chat.try_recv() {
                Some(Event::Exited(error)) => panic!("exited: {error:?}"),
                Some(event) => {
                    act(&event);
                    if let Event::TurnDone { status, error } = event {
                        assert_eq!(status, "completed", "{error:?}");
                        return;
                    }
                }
                None => std::thread::sleep(Duration::from_millis(30)),
            }
        }
        panic!("no end of turn");
    };

    chat.ask(vec![
        Input::Text("What color fills this image? Answer with one English word, no tools.".into()),
        Input::Image(image),
    ]);
    let mut said = String::new();
    turn(&mut |e| {
        if let Event::Text(text) = e {
            said.push_str(text);
        }
        assert!(!matches!(e, Event::Step { .. }), "不用读文件：{e:?}");
    });
    assert!(said.to_lowercase().contains("red"), "{said}");

    chat.configure(&Settings {
        mode: Some("plan".into()),
        ..Default::default()
    });
    chat.ask(vec![Input::Text(
        "Plan: create hello.txt containing hi. One line plan, do not explore, then exit plan mode."
            .into(),
    )]);
    let (mut plans, mut mode, mut files) = (0, String::new(), Vec::new());
    let mut plan = String::new();
    turn(&mut |e| match e {
        Event::Approval(approval) => {
            assert_eq!(approval.what, ApprovalKind::Plan, "改文件不该再问");
            plans += 1;
            if plans == 1 {
                assert!(chat.refuse(&approval.id, "Name the file bye.txt instead."));
            } else {
                assert!(chat.approve(&approval.id, Decision::AllowAndRemember));
            }
        }
        Event::Proposal { text, .. } => plan.clone_from(text),
        Event::ModeChanged(to) => mode.clone_from(to),
        Event::Files(changes) => files.extend(changes.iter().map(|c| c.path.clone())),
        _ => {}
    });
    assert_eq!((plans, mode.as_str()), (2, "acceptEdits"));
    assert!(plan.contains("bye.txt"), "显示的是改过的计划：{plan}");
    assert!(dir.join("bye.txt").exists());
    assert!(files.iter().all(|f| f.ends_with("bye.txt")), "{files:?}");

    assert!(chat.compact_context());
    let mut compaction = Vec::new();
    turn(&mut |e| {
        if matches!(e, Event::Compaction(_) | Event::Error(_)) {
            compaction.push(e.clone());
        }
    });
    assert_eq!(compaction.first(), Some(&Event::Compaction(false)));
    assert_eq!(compaction.len(), 2);
    drop(chat);
    // 进程刚结束时目录还占着。
    for _ in 0..50 {
        if std::fs::remove_dir_all(&dir).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
