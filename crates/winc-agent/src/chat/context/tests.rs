use super::*;
use crate::chat::{Backend, Event, Handled};

fn usage(out: &Handled) -> &ContextUsage {
    let [Event::Context(usage)] = &out.events[..] else {
        panic!("{out:?}")
    };
    usage
}

fn reply(id: &str, body: &str) -> String {
    format!(
        r#"{{"type":"control_response","response":{{"request_id":"{id}","subtype":"success","response":{body}}}}}"#
    )
}

fn request_id(line: &str) -> String {
    let request = Json::parse(line).unwrap();
    assert_eq!(
        request.get("type").unwrap().as_str(),
        Some("control_request")
    );
    assert_eq!(
        request
            .get("request")
            .unwrap()
            .get("subtype")
            .unwrap()
            .as_str(),
        Some("get_context_usage")
    );
    request
        .get("request_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn claude_groups_usage_and_sorts_details() {
    let mut s = Backend::Claude.protocol();
    let ready = s.handle(r#"{"type":"system","subtype":"init"}"#);
    let id = request_id(&ready.send[0]);
    let body = r#"{
        "categories":[
            {"id":"system_prompt","tokens":2861,"kind":"used"},
            {"id":"system_tools","tokens":12536,"kind":"used"},
            {"id":"mcp_tools","tokens":357,"kind":"used"},
            {"id":"mcp_instructions","tokens":88,"kind":"used"},
            {"id":"mcp_tools_deferred","tokens":1267,"isDeferred":true,"kind":"deferred"},
            {"id":"system_tools_deferred","tokens":9316,"isDeferred":true,"kind":"deferred"},
            {"id":"custom_agents","tokens":85,"kind":"used"},
            {"id":"memory_files","tokens":974,"kind":"used"},
            {"id":"skills","tokens":6827,"kind":"used"},
            {"id":"messages","tokens":1232,"kind":"used"},
            {"id":"autocompact_buffer","tokens":33000,"kind":"buffer"},
            {"id":"free_space","tokens":942040,"kind":"free"}],
        "totalTokens":24960,"maxTokens":1000000,"percentage":2,"model":"example",
        "autoCompactThreshold":967000,"isAutoCompactEnabled":true,
        "memoryFiles":[{"path":"CLAUDE.md","type":"User","tokens":517}],
        "mcpTools":[{"name":"mcp__a__b","serverName":"a","tokens":381,"isLoaded":false}],
        "agents":[{"agentType":"x","source":"plugin","tokens":85}],
        "skills":{"totalSkills":2,"tokens":6827,"skillFrontmatter":[{"name":"s","tokens":164},{"name":"large","tokens":6663}]}}"#;
    let out = s.handle(&reply(&id, body));
    let u = usage(&out);
    assert_eq!((u.used, u.max, u.percent), (24960, Some(1000000), Some(2)));
    assert_eq!(u.auto_compact_at, Some(967000));
    assert_eq!(u.categories.len(), 12);
    assert_eq!(u.categories[9].kind, Kind::Free);
    assert!(u.categories[10..].iter().all(|c| c.kind == Kind::Deferred));
    assert_eq!(u.details.len(), 4);
    assert_eq!(u.details[0].items[0].0, "mcp__a__b");
    assert_eq!(u.details[1].items[0].0, "CLAUDE.md");
    assert_eq!(u.details[2].items[0].0, "x");
    assert_eq!(u.details[3].items[0], ("large".into(), 6663));
    assert!(out.send.is_empty());
}

#[test]
fn claude_handles_partial_or_empty_replies() {
    let mut s = Backend::Claude.protocol();
    let id = request_id(&s.request_context_usage().unwrap());
    let out = s.handle(&reply(
        &id,
        r#"{"categories":[
        {"id":"system_tools_deferred","tokens":100},
        {"id":"extra","name":"Extra","tokens":3},
        {"id":"more","tokens":100,"isDeferred":true},
        {"id":"free_space","tokens":5},{"id":"autocompact_buffer","tokens":2},{}],
        "maxTokens":10,"autoCompactThreshold":8,"isAutoCompactEnabled":false}"#,
    ));
    let u = usage(&out);
    assert_eq!((u.used, u.percent, u.auto_compact_at), (3, Some(30), None));
    assert_eq!(u.categories[0].name, CategoryName::Other("Extra".into()));
    assert_eq!(u.categories[1].kind, Kind::Free);
    assert_eq!(u.categories[2].kind, Kind::Buffer);
    assert_eq!(u.categories[3].kind, Kind::Deferred);
    let id = request_id(&s.request_context_usage().unwrap());
    assert!(s.handle(&reply(&id, "{}")).events.is_empty());
    let id = request_id(&s.request_context_usage().unwrap());
    assert_eq!(
        usage(&s.handle(&reply(&id, r#"{"totalTokens":12}"#))).percent,
        None
    );
}

#[test]
fn claude_only_accepts_the_pending_id_and_silently_handles_old_versions() {
    let mut s = Backend::Claude.protocol();
    let id = request_id(&s.request_context_usage().unwrap());
    assert!(
        s.handle(&reply(&format!("{id}0"), r#"{"totalTokens":12}"#))
            .events
            .is_empty()
    );
    assert!(s.request_context_usage().is_none());
    let error = |id: &str| {
        format!(
            r#"{{"type":"control_response","response":{{"request_id":"{id}","subtype":"error","error":"unknown"}}}}"#
        )
    };
    assert_eq!(s.handle(&error(&id)), Handled::default());
    assert!(s.request_context_usage().is_none());
    assert!(matches!(
        &s.handle(&error("winc-init")).events[..],
        [Event::Error(_)]
    ));
}

#[test]
fn claude_is_asked_as_soon_as_it_has_started() {
    let mut s = Backend::Claude.protocol();
    let started = s.handle(&reply("winc-init", "{}"));
    let id = request_id(&started.send[0]);
    // 第一个问题带来的 `init` 不重复问，等答复回来再补问。
    let init = s.handle(r#"{"type":"system","subtype":"init"}"#);
    assert!(init.send.is_empty());
    let out = s.handle(&reply(&id, r#"{"totalTokens":5}"#));
    assert_eq!(usage(&out).used, 5);
    assert_eq!(out.send.len(), 1);
}

#[test]
#[ignore = "需要本机的 claude，不发消息"]
fn the_real_claude_reports_its_usage_before_the_first_message() {
    let dir = std::env::temp_dir();
    let chat = crate::chat::Chat::start(
        Backend::Claude,
        &dir,
        &Default::default(),
        None,
        None,
        || {},
    )
    .expect("start claude");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while std::time::Instant::now() < deadline {
        match chat.try_recv() {
            Some(Event::Context(usage)) => {
                println!("{} / {:?}", usage.used, usage.max);
                assert!(usage.max.is_some() && usage.percent.is_some());
                assert!(usage.categories.iter().any(|c| c.kind == Kind::Free));
                assert!(!usage.details.is_empty());
                return;
            }
            Some(Event::Exited(error)) => panic!("exited: {error:?}"),
            Some(Event::Error(error)) => panic!("error: {error}"),
            _ => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    }
    panic!("no usage within 60s");
}

#[test]
fn claude_refreshes_after_compaction_and_turn_end_without_overlapping() {
    let mut s = Backend::Claude.protocol();
    let done = s.handle(r#"{"type":"system","subtype":"compact_boundary"}"#);
    let id = request_id(&done.send[0]);
    assert!(s.handle(r#"{"type":"result"}"#).send.is_empty());
    let next = s.handle(&reply(&id, r#"{"totalTokens":5}"#));
    assert_eq!(next.send.len(), 1);
    assert_ne!(id, request_id(&next.send[0]));
    assert!(
        s.handle(&reply(&id, r#"{"totalTokens":5}"#))
            .events
            .is_empty()
    );
}

#[test]
fn codex_uses_the_last_count_for_the_current_thread_only() {
    let mut s = Backend::Codex.protocol();
    assert!(s.request_context_usage().is_none());
    let update = r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"main","turnId":"a","tokenUsage":{"last":{"totalTokens":269000},"total":{"totalTokens":999999},"modelContextWindow":400000}}}"#;
    assert!(s.handle(update).events.is_empty());
    s.opening(std::path::Path::new("."), None);
    s.handle(r#"{"id":2,"result":{"thread":{"id":"main"}}}"#);
    assert!(s.handle(&update.replace("main", "child")).events.is_empty());
    assert!(
        s.handle(&update.replace(r#""threadId":"main","#, ""))
            .events
            .is_empty()
    );
    let out = s.handle(update);
    let u = usage(&out);
    assert_eq!((u.used, u.max, u.percent), (269000, Some(400000), Some(67)));
    assert!(u.categories.is_empty() && u.details.is_empty());
    let out = s.handle(&update.replace("400000", "null"));
    let u = usage(&out);
    assert_eq!((u.used, u.max, u.percent), (269000, None, None));
}
