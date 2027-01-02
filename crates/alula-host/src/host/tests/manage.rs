//! 手机上永久删除：Agent 在后台做完才答复。

use super::*;

#[test]
fn reader_previews_only_archived_text_without_opening_the_session() {
    let mut service = Service::new(&[]);
    let id = "018f9716-3742-7796-951a-f1361f044dee";
    let dir = service.dir.path();
    let file = dir.join("agent-chat.json");
    let archived = dir.join("state/archived_sessions");
    std::fs::create_dir_all(&archived).unwrap();
    let rollout = archived.join(format!("rollout-2026-01-01-{id}.jsonl"));
    std::fs::write(&rollout, r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"升级"},{"type":"input_image","image_url":"data:image/png;base64,AAA"}]}}
{"type":"response_item","payload":{"type":"function_call","name":"tool","arguments":"hidden"}}
{"type":"response_item","payload":{"type":"reasoning","text":"hidden"}}
{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"完成"}]}}"#).unwrap();
    let project = Json::String(dir.to_string_lossy().into()).compact();
    let record = |agent: &str, session: &str, archived: bool| {
        format!(
            r#"{{"dir":{project},"backend":"{agent}","session":"{session}","title":"test","updated":5,"brief":"完成","archived":{archived},"unread":true}}"#
        )
    };
    let records = [
        record("codex", id, true),
        record(Backend::Antigravity.key(), id, true),
        record("claude", "../outside", true),
        record("claude", id, false),
    ]
    .join(",");
    let original = format!(r#"{{"version":2,"sessions":[{records}]}}"#);
    std::fs::write(&file, &original).unwrap();
    saved::use_file_for_test(Some(file.clone()));
    let (_, mut client, _) = service.pair(Access::Read);
    let request = |agent: &str| format!(r#"{{"record":"{agent}:{id}"}}"#);
    service.serve(|| {
        let result = client.ok("archive.list", "{}");
        let rows = list(&result, "sessions");
        assert_eq!(rows.len(), 3);
        assert_eq!(text(&rows[0], "summary"), "完成");
        assert_eq!(rows[0].get("preview").and_then(Json::as_bool), Some(true));
        assert!(rows[1..].iter().all(|r| r.get("preview").is_none()));
        assert_eq!(
            client.err("archive.preview", &request(Backend::Antigravity.key())),
            "not_possible"
        );
        assert_eq!(
            client.err("archive.preview", &request("claude")),
            "not_found"
        );
        assert_eq!(
            client.err("archive.preview", r#"{"record":"claude:../outside"}"#),
            "not_possible"
        );
        let result = client.ok("archive.preview", &request("codex"));
        let messages = list(&result, "messages");
        assert_eq!(messages.len(), 2);
        assert_eq!(text(&messages[0], "role"), "user");
        assert_eq!(text(&messages[0], "text"), "升级");
        assert_eq!(text(&messages[1], "role"), "agent");
        assert_eq!(text(&messages[1], "text"), "完成");
        // 还没同步归档时，文件仍在原来的 sessions 目录。
        let sessions = archived.with_file_name("sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        let moved = sessions.join(rollout.file_name().unwrap());
        std::fs::rename(rollout, &moved).unwrap();
        assert_eq!(client.ok("archive.preview", &request("codex")), result);
        std::fs::remove_file(moved).unwrap();
        assert_eq!(
            client.err("archive.preview", &request("codex")),
            "not_possible"
        );
    });
    assert_eq!(std::fs::read_to_string(file).unwrap(), original);
    assert_eq!(service.shell.hub.open().count(), 0);
}

#[test]
fn deleting_for_good_answers_only_when_the_agent_is_done() {
    let mut service = Service::new(&[]);
    // 没有这个程序：一定删不成。
    let missing = service.dir.path().join("no-codex");
    service.shell.settings = AgentSettings::with_program(Backend::Codex, missing);
    service.shell.settings.enabled = true;
    let file = service.dir.path().join("agent-chat.json");
    let dir = Json::String(service.dir.path().to_string_lossy().into()).compact();
    let record = |id: &str, archived: bool| {
        format!(
            r#"{{"dir":{dir},"backend":"codex","session":"{id}","title":"{id}","updated":5,"archived":{archived}}}"#
        )
    };
    let all = [record("one", false), record("two", true)].join(",");
    std::fs::write(&file, format!(r#"{{"version":2,"sessions":[{all}]}}"#)).unwrap();
    saved::use_file_for_test(Some(file));
    // 刚送过一次，要等一下才列出这些记录。
    let one = (Backend::Codex, "one".to_owned());
    service.until(|s| {
        s.host().settle();
        s.shell.hub.phone.shelf.id(&one).is_some()
    });

    let (_, mut client, hello) = service.pair(Access::Operate);
    let session = &list(&hello, "sessions")[0];
    let can = |session: &Json, what: &str| {
        (list(session, "can").iter()).any(|can| can.as_str() == Some(what))
    };
    assert!(can(session, "delete_forever"));
    let id = text(session, "id").to_owned();
    service.serve(|| {
        let delete = format!(r#"{{"session":"{id}","forever":true,"warned":false}}"#);
        assert_eq!(client.err("session.delete", &delete), "failed");
        // 先去掉，没删成又列回来，编号可能变了。
        let event = loop {
            let data = client.event("sessions");
            if !list(&data, "changed").is_empty() {
                break data;
            }
        };
        assert_eq!(text(&list(&event, "changed")[0], "record"), "codex:one");

        let archived = client.ok("archive.list", "{}");
        assert!(can(&list(&archived, "sessions")[0], "delete_forever"));
        let delete = r#"{"record":"codex:two","forever":true}"#;
        assert_eq!(client.err("archive.delete", delete), "failed");
        let delete = delete.replace("true", "false");
        client.ok("archive.delete", &delete);
        assert_eq!(client.err("archive.delete", &delete), "not_found");
    });
    let left = saved::load_saved();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].session, "one", "没删成的还在");
    assert!(service.shell.hub.phone.deleting.is_empty());
    let errors = (service.shell.told.iter()).filter(|(kind, _)| *kind == NoticeKind::Error);
    assert_eq!(errors.count(), 2, "电脑上说明原因");
}
