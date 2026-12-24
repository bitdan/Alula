use super::super::EntryKind;
use super::test_support::*;
use super::*;
use crate::tasks::TaskState;
use alula_agent::chat::{Event, RateLimit, Settings};

#[test]
fn consent_is_local_and_cancellation_removes_the_card() {
    let mut h = AgentHub::default();
    let mut s = lead("one");
    for action in 0..5 {
        call(&mut s, "delegate");
        run(&mut h, &mut s);
        assert_eq!(s.task_state(), TaskState::Asking);
        assert!(s.row(None).card.is_none());
        assert!(
            matches!(&s.approvals[0].what,ApprovalKind::Delegation{title,text,mode,folder,worktree:false} if title=="修复" && text=="task text" && mode=="auto" && folder=="F:/work")
        );
        match action {
            0 => {
                s.approve(Decision::Deny);
                run(&mut h, &mut s);
                assert!(result(&mut s).unwrap_err().contains("declined"));
            }
            1 => {
                s.apply(Event::Resolved(Json::String("call".into())));
            }
            2 => {
                s.interrupt_turn();
            }
            3 => {
                s.apply(Event::Exited(None));
            }
            _ => {
                s.approve(Decision::Allow);
                s.links.answers = None;
            }
        }
        run(&mut h, &mut s);
        assert!(!s.asking() && h.parked.is_empty());
    }
}

#[test]
fn one_worker_and_recheck_after_consent() {
    let mut h = AgentHub::default();
    let mut a = lead("one");
    let mut b = lead("two");
    call(&mut a, "delegate");
    run(&mut h, &mut a);
    start(&mut h, &mut b);
    assert_eq!(h.active(), 1);
    assert!(b.links.unfinished);
    call(&mut b, "follow_up");
    run(&mut h, &mut b);
    assert!(result(&mut b).is_err());
    a.approve(Decision::Allow);
    run(&mut h, &mut a);
    assert!(result(&mut a).unwrap_err().contains("folder"));
    for name in ["delegate", "follow_up", "status", "stop"] {
        call(&mut a, name);
        run(&mut h, &mut a);
        assert!(result(&mut a).is_err() && !a.asking());
    }
    let w = &mut h.parked[0];
    assert_eq!(w.backend, Backend::Codex);
    assert_eq!(w.dir, b.dir);
    assert!(!w.can_lead());
    assert_eq!(
        w.flow.waiting_for_test(),
        [format!("{PREAMBLE}\n\n修复\n\ntask text")]
    );
    w.apply(Event::Approval(Approval {
        id: Json::Null,
        what: ApprovalKind::Plan,
        remember: Remember::No,
        decisions: vec![],
    }));
    call(&mut b, "status");
    run(&mut h, &mut b);
    assert!(result(&mut b).unwrap().contains("waiting for the user"));
    assert!(b.flow.waiting.is_empty());
    assert!(h.take(&b.dir).is_none());
    call(&mut b, "stop");
    run(&mut h, &mut b);
    assert_eq!(h.active(), 0);
    assert_eq!(b.flow.waiting.len(), 1);
    call(&mut b, "stop");
    run(&mut h, &mut b);
    assert_eq!(b.flow.waiting.len(), 1);
    call(&mut b, "follow_up");
    run(&mut h, &mut b);
    assert!(b.asking());
}

#[test]
fn reworks_renew_in_pairs_even_when_trusted() {
    let mut h = AgentHub::default();
    let mut s = lead("one");
    start(&mut h, &mut s);
    for i in 1..=5 {
        finish(&mut h.parked[0]);
        call(&mut s, "follow_up");
        run(&mut h, &mut s);
        assert_eq!(s.asking(), i == 3 || i == 5);
        if s.asking() {
            assert_eq!(s.approvals[0].decisions, [Decision::Allow, Decision::Deny]);
            assert_eq!(s.approvals[0].remember, Remember::No);
            assert_eq!(s.rework_reason(&s.approvals[0].id), t!("agent-lead-spent"));
            s.approve(Decision::Allow);
            run(&mut h, &mut s);
        }
        assert!(result(&mut s).is_ok());
        let w = &h.parked[0];
        assert_eq!(w.flow.waiting_for_test(), ["again"]);
        let meta = w.links.worker.as_ref().unwrap();
        assert_eq!((meta.used, meta.left), (i, i % 2));
    }
}

#[test]
fn schema_and_bad_input() {
    assert_eq!(tools().len(), 5);
    for tool in tools() {
        for key in tool.schema.get("required").unwrap().as_array().unwrap() {
            let property = tool
                .schema
                .get("properties")
                .unwrap()
                .get(key.as_str().unwrap())
                .unwrap();
            assert!(
                !property
                    .get("description")
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .is_empty()
            );
        }
        for key in ["permission", "sandbox", "model", "folder"] {
            assert!(!tool.schema.compact().contains(key));
        }
    }
    let mut h = AgentHub::default();
    let mut s = lead("one");
    for (name, arg) in [
        ("integrate", r#"{"id":1.5}"#),
        ("delegate", r#"{"title":" ","task":"x"}"#),
        ("delegate", r#"{"title":"ok","task":""}"#),
        (
            "delegate",
            &format!(r#"{{"title":"{}","task":"x"}}"#, "好".repeat(101)),
        ),
        ("delegate", r#"{"title":"ok","task":"x"}"#),
        ("delegate", r#"{"title":"ok","task":"x","place":"other"}"#),
        ("status", r#"{"id":1.5}"#),
        ("stop", r#"{"id":0}"#),
    ] {
        s.host_call(Json::Null, name.into(), Json::parse(arg).unwrap());
        run(&mut h, &mut s);
        assert!(result(&mut s).is_err() && !s.asking());
    }
}

#[test]
fn report_once_per_turn_and_never_wake_paused_or_busy() {
    for state in ["idle", "stopped", "busy", "failed", "paused"] {
        let mut h = AgentHub::default();
        let mut s = lead("one");
        start(&mut h, &mut s);
        match state {
            "stopped" => {
                s.apply(Event::Exited(None));
            }
            "busy" => s.flow.begin_turn(),
            "failed" => s.flow.failed = true,
            "paused" => {
                s.queue_for_test("first");
                s.flow.pause();
            }
            _ => {}
        }
        let w = &mut h.parked[0];
        w.apply(Event::Text("early".into()));
        w.apply(Event::MessageDone);
        w.apply(Event::Text("好".repeat(30001)));
        w.worker_event(&Event::Files(vec![alula_agent::chat::FileChange {
            path: "file.rs".into(),
            kind: "update".into(),
            original: None,
            written: None,
            diff: String::new(),
        }]));
        finish(w);
        w.apply(Event::Exited(None));
        h.park(s);
        let starts = std::cell::Cell::new(0);
        settle(
            &mut h.parked.iter_mut().collect(),
            &mut vec![],
            true,
            |_| {
                starts.set(starts.get() + 1);
                true
            },
        );
        assert_eq!(starts.get(), usize::from(state == "idle"));
        let s = &h.parked[1];
        let messages = s.flow.waiting_for_test();
        let body = messages.last().unwrap();
        assert_eq!(messages.len(), 1 + usize::from(state == "paused"));
        assert!(
            body.contains("Truncated")
                && body.contains("file.rs")
                && body.contains("actual diff")
                && !body.contains("early")
        );
        assert!(s.flow.waiting.back().unwrap().shown.len() < 100);
        let w = &mut h.parked[0];
        w.apply(Event::TurnStarted);
        w.apply(Event::Text("user turn".into()));
        finish(w);
        let body = &w.links.reports[0].2;
        assert!(body.contains("user turn") && !body.contains("file.rs"));
    }
}

#[test]
fn failure_and_quota_terminate_exactly_once() {
    let mut s = lead("one");
    s.links.trusted = true;
    call(&mut s, "delegate");
    let mut added = vec![];
    settle(&mut vec![&mut s], &mut added, true, |_| false);
    assert!(s.flow.waiting_for_test()[0].contains("failed to start"));
    let w = &mut added[0];
    assert!(!w.active());
    assert_eq!(w.links.worker.as_ref().unwrap().state, Progress::Failed);
    for failure in [
        Event::OpenFailed("oops".into()),
        Event::Exited(Some("oops".into())),
    ] {
        w.begin_worker();
        w.apply(failure);
        assert!(!w.worker_running());
        assert_eq!(w.links.reports.pop().unwrap().2.matches("oops").count(), 1);
    }
    w.begin_worker();
    w.apply(Event::RateLimit(RateLimit {
        window: "five_hour".into(),
        resets: Some(4000000000),
        used: Some(1.),
        rejected: true,
    }));
    w.toggle_auto_resume();
    w.apply(Event::TurnDone {
        status: "failed".into(),
        error: None,
    });
    w.apply(Event::Exited(None));
    assert_eq!(w.links.worker.as_ref().unwrap().state, Progress::Quota);
    assert!(w.links.notice.is_some());
    assert_eq!(w.links.reports.len(), 1);
    assert!(w.links.reports[0].2.contains("4000000000"));
}

#[test]
fn restart_rebind_remove_and_preferences() {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("records.json")));
    let mut h = AgentHub::default();
    let mut s = lead("one");
    let prefs = Settings {
        mode: Some("full".into()),
        model: Some("model".into()),
        effort: Some("high".into()),
    };
    s.settings.insert(Backend::Codex, prefs.clone());
    start(&mut h, &mut s);
    let w = &mut h.parked[0];
    assert_eq!(w.settings().mode.as_deref(), Some("auto"));
    assert_eq!(w.settings().model, prefs.model);
    assert_eq!(w.settings[&Backend::Codex], prefs);
    w.session = Some("thread".into());
    saved::remember(w, None);
    s.apply(Event::Session("two".into()));
    saved::remember(&s, Some("one"));
    run(&mut h, &mut s);
    assert_eq!(h.parked[0].links.worker.as_ref().unwrap().lead, "two");
    let data = saved::Saved::load();
    assert!(data.sessions.iter().all(|r| data.protected(r)));
    recover();
    recover();
    let data = saved::Saved::load();
    let record = data.sessions.iter().find(|r| r.session == "two").unwrap();
    let mut s = lead("two");
    s.restore_links(record);
    assert!(s.links.leads && !s.links.trusted);
    assert_eq!(s.flow.waiting.len(), 1);
    assert!(s.flow.waiting_for_test()[0].contains("interrupted"));
    let mut h = AgentHub::default();
    call(&mut s, "status");
    run(&mut h, &mut s);
    assert!(result(&mut s).unwrap().contains("interrupted"));
    call(&mut s, "follow_up");
    run(&mut h, &mut s);
    assert!(s.asking() && h.parked.is_empty());
    s.approve(Decision::Allow);
    run(&mut h, &mut s);
    assert_eq!(h.parked[0].record_id(), Some("thread"));
    saved::forget(Backend::Codex, "thread");
    h.removed_links.push((Backend::Codex, "thread".into()));
    h.settle_leads(std::iter::once(&mut s), true, &Default::default(), None);
    call(&mut s, "status");
    run(&mut h, &mut s);
    assert!(result(&mut s).is_err());
    start(&mut h, &mut s);
    assert_eq!(s.links.last_task, 2);
    let w = h.parked.last_mut().unwrap();
    w.session = Some("thread2".into());
    saved::remember(w, None);
    saved::forget(Backend::Claude, "two");
    assert!(
        saved::Saved::load()
            .sessions
            .iter()
            .all(|r| r.worker.is_none())
    );
    saved::use_file_for_test(None);
}

#[test]
fn interrupted_rework_spends_only_the_remaining_credit() {
    let mut h = AgentHub::default();
    let mut s = lead("one");
    start(&mut h, &mut s);
    let w = &mut h.parked[0];
    finish(w);
    call(&mut s, "follow_up");
    run(&mut h, &mut s);
    let w = &mut h.parked[0];
    w.flow.drop_waiting();
    w.apply(Event::TurnDone {
        status: "interrupted".into(),
        error: Some("cancel".into()),
    });
    let meta = w.links.worker.as_mut().unwrap();
    meta.outcome = "arbitrary text".into();
    assert!(Worker::parse(&meta.json()).unwrap().interrupted);
    run(&mut h, &mut s);
    assert!(
        s.flow
            .waiting_for_test()
            .last()
            .unwrap()
            .contains("Do not resume")
    );
    for decision in [Decision::Deny, Decision::Allow] {
        call(&mut s, "follow_up");
        run(&mut h, &mut s);
        assert_eq!(s.approvals[0].decisions, [Decision::Allow, Decision::Deny]);
        assert_eq!(
            s.rework_reason(&s.approvals[0].id),
            t!("agent-lead-interrupted")
        );
        s.approve(decision);
        run(&mut h, &mut s);
        assert_eq!(h.parked[0].worker_running(), decision == Decision::Allow);
    }
    let w = h.parked[0].links.worker.as_ref().unwrap();
    assert_eq!((w.used, w.left), (2, 0));
}

#[test]
fn a_broken_pipe_keeps_exit_details_and_never_requeues() {
    let mut ordinary = Session::default();
    ordinary.queue_for_test("test");
    assert!(ordinary.send_next(|_, _, _| false));
    assert!(ordinary.flow.waiting.is_empty());
    assert!(
        ordinary
            .worker_exit_deadline(std::time::Instant::now())
            .is_none()
    );
    assert!(ordinary.busy() && !ordinary.flow.failed);
    ordinary.apply(Event::Exited(Some("stderr detail".into())));
    assert!(
        ordinary
            .entries
            .last()
            .unwrap()
            .text
            .contains("stderr detail")
    );
    assert!(!ordinary.flow.failed);

    let mut h = AgentHub::default();
    start(&mut h, &mut lead("one"));
    let w = &mut h.parked[0];
    assert!(w.send_next(|_, _, _| false));
    assert!(w.flow.waiting.is_empty());
    let until = w.rest(std::time::Instant::now(), true).unwrap();
    w.apply(Event::Exited(Some("stderr detail".into())));
    assert!(w.links.reports[0].2.contains("stderr detail"));
    w.rest(until, true);
    assert_eq!(w.links.reports.len(), 1);
    w.queue_for_test("again");
    assert!(w.send_next(|_, _, _| false));
    w.rest(until + std::time::Duration::from_secs(2), false);
    assert_eq!(w.links.reports.len(), 2);
    assert!(!w.active() && w.flow.waiting.is_empty());
}

#[test]
fn disabled_or_quitting_only_queues_reports() {
    for quitting in [false, true] {
        let mut h = AgentHub::default();
        let mut s = lead("one");
        start(&mut h, &mut s);
        h.parked[0].stop();
        call(&mut s, "delegate");
        h.set_quitting(quitting);
        h.settle_leads(std::iter::once(&mut s), quitting, &Default::default(), None);
        assert_eq!(h.parked.len(), 1);
        assert_eq!(s.flow.waiting.len(), 1);
        assert!(s.flow.can_resume());
        assert!(result(&mut s).is_err());
    }
}

#[test]
fn stale_lead_is_forgotten_but_worker_keeps_its_thread() {
    use super::super::Effect;
    let mut s = lead("gone");
    s.session = None;
    s.flow.resume = Some("gone".into());
    assert_eq!(
        s.apply(Event::Exited(None)),
        [Effect::Forget(Backend::Claude, "gone".into())]
    );
    assert!(!s.links.leads);
    let mut s = lead("gone");
    s.session = None;
    s.flow.resume = Some("gone".into());
    s.flow.auto_resume = true;
    s.queue_for_test("report");
    s.flow.pause();
    assert_eq!(
        s.apply(Event::OpenFailed("missing".into())),
        [
            Effect::Forget(Backend::Claude, "gone".into()),
            Effect::StartFresh
        ]
    );
    assert!(s.flow.can_resume());
    let mut h = AgentHub::default();
    start(&mut h, &mut lead("one"));
    let w = &mut h.parked[0];
    w.flow.resume = Some("thread".into());
    assert!(w.apply(Event::Exited(None)).is_empty());
    assert_eq!(w.record_id(), Some("thread"));
}

#[test]
fn restored_reports_wait_for_a_question_unless_paused_again() {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut h = AgentHub::default();
    let mut s = lead("one");
    start(&mut h, &mut s);
    finish(&mut h.parked[0]);
    run(&mut h, &mut s);
    let data = saved::Saved::load();
    let r = &data.sessions[0];
    for paused in [false, true] {
        let mut chat = lead("one");
        chat.restore_links(r);
        assert!(chat.flow.take_next().is_none());
        if paused {
            chat.flow.pause();
        }
        chat.flow
            .question("ask".into(), vec![Input::Text("ask".into())]);
        if paused {
            assert!(chat.flow.take_next().is_none());
            continue;
        }
        assert!(chat.send_next(|_, input, note| {
            assert_eq!(note, Some(LeadNote::Enabled));
            assert_eq!(report::body(&input), Some(r.reports[0].1.as_str()));
            true
        }));
        assert_eq!(chat.flow.waiting.front().unwrap().shown, "ask");
        chat.restore(vec![alula_agent::chat::Past::User(r.reports[0].1.clone())]);
        assert_eq!(chat.entries.len(), 3);
        assert_eq!(chat.entries[2].kind, EntryKind::Note);
        for entry in &chat.entries[..2] {
            assert_eq!(entry.kind, EntryKind::Tool);
            let tool = entry.tool.as_ref().unwrap();
            assert!(!tool.open);
            assert!(report::is_report(&tool.detail));
            assert_eq!(tool.detail, r.reports[0].1);
        }
    }
    saved::use_file_for_test(None);
}

#[test]
fn history_hides_only_delegation_rows() {
    use alula_agent::chat::Past;
    let mut s = lead("one");
    s.apply(Event::History(
        [
            "mcp__alula__delegate",
            "mcp__alula__follow_up",
            "mcp__other__delegate",
        ]
        .into_iter()
        .map(|name| Past::Step {
            text: name.into(),
            ok: true,
            output: "accepted".into(),
        })
        .collect(),
    ));
    let tools: Vec<_> = s
        .entries
        .iter()
        .filter_map(|e| e.tool.as_ref().map(|t| t.title.as_str()))
        .collect();
    assert_eq!(tools, ["MCP · other / delegate"]);
}

/// 模拟写入，说明和输入分别检查。
fn send_note(s: &mut Session, text: &str, success: bool) -> Option<LeadNote> {
    s.queue_for_test(text);
    assert_eq!(s.flow.waiting_for_test(), [text]);
    let mut sent = None;
    assert!(s.send_next(|_, input, note| {
        assert_eq!(input, [Input::Text(text.into())]);
        sent = note;
        success
    }));
    assert_eq!(s.entries.last().unwrap().text, text);
    if success {
        s.finish_turn("completed");
    }
    sent
}

#[test]
fn lead_note_once_per_process_and_successful_compaction() {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("records.json")));
    let mut s = lead("one");
    let on = Some(LeadNote::Enabled);
    assert_eq!(send_note(&mut s, "/help", true), None);
    assert_eq!(send_note(&mut s, "/compact context", true), None);
    assert_eq!(send_note(&mut s, "first", false), on);
    assert!(!s.links.announced);
    s.apply(Event::Exited(None));
    assert_eq!(send_note(&mut s, "retry", true), on);
    assert_eq!(send_note(&mut s, "second", true), None);
    s.apply(Event::Compaction(false));
    assert_eq!(send_note(&mut s, "still same", true), None);
    s.apply(Event::Compaction(true));
    assert_eq!(send_note(&mut s, "/context", true), None);
    assert_eq!(send_note(&mut s, "after", true), on);
    assert_eq!(send_note(&mut s, "again", true), None);
    s.stop();
    assert_eq!(send_note(&mut s, "restart", true), on);
    saved::use_file_for_test(None);
}

#[test]
fn lead_note_off_survives_reopen_and_write_failure() {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("records.json")));
    let mut s = lead("one");
    s.session = None;
    s.toggle_leads();
    assert_eq!(send_note(&mut s, "ordinary", true), None);
    s.toggle_leads();
    assert_eq!(
        send_note(&mut s, "implement", true),
        Some(LeadNote::Enabled)
    );
    s.session = Some("one".into());
    saved::remember(&s, None);
    s.toggle_leads();
    let reopen = || {
        let mut chat = Session::default();
        chat.flow.resume = Some("one".into());
        let data = saved::Saved::load();
        assert_eq!(data.sessions[0].title, "ordinary");
        chat.restore_links(&data.sessions[0]);
        assert!(!chat.links.leads);
        chat
    };
    let mut s = reopen();
    assert_eq!(s.restart_id(), Some("one"));
    assert_eq!(send_note(&mut s, "/help", true), None);
    let off = Some(LeadNote::Disabled);
    assert_eq!(send_note(&mut s, "first", false), off);
    assert!(s.apply(Event::Exited(None)).is_empty());
    assert_eq!(s.restart_id(), Some("one"));
    assert_eq!(send_note(&mut reopen(), "retry", true), off);
    let mut s = reopen();
    assert_eq!(send_note(&mut s, "again", true), None);
    s.apply(Event::Compaction(true));
    assert_eq!(send_note(&mut s, "after compact", true), None);
    saved::use_file_for_test(None);
}

#[test]
fn lead_note_only_for_independent_claude() {
    let input = [Input::Text("work".into())];
    let mut s = lead("one");
    s.side = true;
    assert_eq!(s.lead_note(&input), None);
    s.side = false;
    for other in [Backend::Codex, Backend::Antigravity] {
        s.backend = other;
        assert_eq!(s.lead_note(&input), None);
    }
    s.backend = Backend::Claude;
    s.session = None;
    s.flow.fork_source = Some("one".into());
    assert_eq!(s.lead_note(&input), None);
    assert_eq!(s.fresh().lead_note(&input), None);
    assert_eq!(Session::default().lead_note(&input), None);
}

#[test]
fn delegated_question_keeps_its_title_without_worker_metadata() {
    let mut fresh = Session::default();
    fresh.push(
        EntryKind::User,
        format!("{PREAMBLE}\n\n等着被停止\n\n任务正文"),
    );
    assert_eq!(fresh.title().as_deref(), Some("等着被停止"));

    let mut restored = Session::default();
    let text = [PREAMBLE, "等着被停止", "任务正文"].join("\n");
    restored.apply(Event::History(vec![alula_agent::chat::Past::User(text)]));
    restored.push(EntryKind::User, "继续");
    assert_eq!(restored.title().as_deref(), Some("等着被停止"));
}
