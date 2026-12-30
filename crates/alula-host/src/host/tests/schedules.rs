use super::*;

#[test]
fn phone_manages_a_task_and_answers_its_approval() {
    const OP: &str = "schedule.manage";
    const LIST: &str = r#"{"action":"list"}"#;
    let mut service = Service::new(&[
        command("scheduled"),
        Step::Wait("approved"),
        delta("finished"),
        done(),
    ]);
    let dir = service.dir.path().to_owned();
    service.shell.hub.schedule = crate::schedule::Schedule::load(dir.join("schedules")).unwrap();
    let project = Json::String(dir.to_string_lossy().into()).compact();
    let create = format!(
        r#"{{"action":"create","project":{project},"agent":"Claude","mode":"default","model":"","effort":"","name":"check","prompt":"inspect","repeat":"daily","time":"09:00"}}"#
    );
    let (_, mut reader, _) = service.pair(Access::Read);
    service.serve(|| assert_eq!(reader.err(OP, &create), "forbidden"));
    let (_, mut client, _) = service.pair(Access::Operate);
    service.serve(|| {
        assert_eq!(
            client.err(OP, &create.replace("default", "bypassPermissions")),
            "needs_computer"
        );
        assert_eq!(
            client.err(OP, &create.replace("daily", "weekly:8")),
            "bad_request"
        );
        let created = client.ok(OP, &create);
        assert_eq!(text(&list(&created, "tasks")[0], "id"), "1");
        let edit = create
            .replace("create", r#"edit","id":"1"#)
            .replace("daily", "weekly:3");
        let changed = client.ok(OP, &edit);
        assert_eq!(text(&list(&changed, "tasks")[0], "repeat"), "weekly:3");
        for (action, paused) in [("pause", true), ("resume", false)] {
            let result = client.ok(OP, &format!(r#"{{"action":"{action}","id":"1"}}"#));
            assert_eq!(
                list(&result, "tasks")[0]
                    .get("paused")
                    .and_then(Json::as_bool),
                Some(paused)
            );
        }
        client.ok(OP, r#"{"action":"run","id":"1"}"#);
    });
    service.until(|s| {
        s.shell.hub.schedule.tasks()[0]
            .runs
            .iter()
            .any(|r| r.outcome == crate::schedule::Outcome::Asking)
    });
    let id = service.serve(|| {
        let result = client.ok(OP, LIST);
        let run = &list(&list(&result, "tasks")[0], "runs")[0];
        assert_eq!(text(run, "outcome"), "Asking");
        let id = text(run, "session");
        let session = until(&mut client, id, |s| !list(s, "cards").is_empty());
        let card = text(&list(&session, "cards")[0], "id");
        client.ok(
            "card.answer",
            &format!(r#"{{"session":"{id}","card":"{card}","answer":{{"decision":"allow"}}}}"#),
        );
        id.to_owned()
    });
    service.let_go("approved");
    service.until(|s| {
        s.shell.hub.schedule.tasks()[0].runs[0].outcome == crate::schedule::Outcome::Done
    });
    service.serve(|| {
        let result = client.ok(OP, LIST);
        let run = &list(&list(&result, "tasks")[0], "runs")[0];
        assert_eq!(text(run, "session"), id);
        assert_eq!(text(run, "outcome"), "Done");
        assert!(
            client
                .ok("session.open", &format!(r#"{{"session":"{id}"}}"#))
                .compact()
                .contains("finished")
        );
    });
}
