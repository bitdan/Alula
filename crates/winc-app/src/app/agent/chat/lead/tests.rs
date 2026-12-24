use super::super::{ChatHit, EntryKind, MenuKind};
use super::*;
use crate::app::App;
use crate::app::UserEvent;
use crate::app::agent::AgentEvent;
use crate::app::agent::tasks::{Line, Overview, Step, TaskAction, TaskCommand, TaskState};
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::app::snapshot::{blank_app, paint, shoot_if_asked};
use alula_agent::chat::{Event, RateLimit, Settings};
use std::sync::{Arc, OnceLock};

fn lead(id: &str) -> Session {
    Session {
        session: Some(id.into()),
        dir: PathBuf::from("F:/work"),
        links: Links {
            leads: true,
            answers: Some(Vec::new()),
            ..Links::default()
        },
        ..Session::default()
    }
}

fn call(s: &mut Session, name: &str) {
    let args = Json::parse(
        r#"{"place":"here","title":"修复","task":"task text","id":1,"message":"again",
            "mode":"full","folder":"elsewhere"}"#,
    )
    .unwrap();
    s.apply(Event::HostToolCall {
        id: Json::String("call".into()),
        name: name.into(),
        arguments: args,
    });
}

fn run(h: &mut AgentHub, s: &mut Session) {
    let mut added = Vec::new();
    let mut live = std::iter::once(s).chain(h.parked.iter_mut()).collect();
    settle(&mut live, &mut added, true, |_| true);
    h.parked.extend(added);
}

fn result(s: &mut Session) -> Result<String, String> {
    s.links.answers.as_mut().unwrap().pop().unwrap()
}

fn start(h: &mut AgentHub, s: &mut Session) {
    call(s, "delegate");
    run(h, s);
    s.approve(Decision::AllowAndRemember);
    run(h, s);
    assert!(result(s).unwrap().contains("Do not poll"));
}

fn finish(w: &mut Session) {
    w.flow.drop_waiting();
    w.apply(Event::TurnDone {
        status: "completed".into(),
        error: None,
    });
}

#[test]
fn toggle_only_on_idle_claude() {
    let mut app = blank_app(false);
    assert!(!app.agent.chat.links.leads);
    app.agent.chat.side = true;
    app.toggle_agent_leads();
    assert!(!app.agent.chat.links.leads);
    app.agent.chat.side = false;
    app.agent.chat.backend = Backend::Codex;
    app.toggle_agent_leads();
    assert!(!app.agent.chat.links.leads);
    app.agent.chat.backend = Backend::Claude;
    app.agent.chat.queue_for_test("draft");
    app.toggle_agent_leads();
    assert!(app.agent.chat.links.leads);
    app.agent.chat.links.unfinished = true;
    app.toggle_agent_leads();
    assert!(app.agent.chat.links.leads);
    app.agent.chat.links.unfinished = false;
    app.agent.chat.flow.begin_turn();
    app.toggle_agent_leads();
    assert!(app.agent.chat.links.leads);
    assert!(!app.agent.chat.fresh().links.leads);
    assert_eq!(app.agent.chat.flow.waiting_for_test(), ["draft"]);
    app.agent.chat.reset_conversation();
    assert!(!app.agent.chat.links.leads);
}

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
fn startup_interruption_and_report_removal_are_durable() {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut h = AgentHub::default();
    let mut s = lead("one");
    start(&mut h, &mut s);
    let before = saved::Saved::load();
    assert!(before.protected(&before.sessions[0]));
    recover();
    recover();
    let data = saved::Saved::load();
    let r = &data.sessions[0];
    assert_eq!(r.reports.len(), 1);
    assert!(r.reports[0].1.contains("Do not resume"));
    let mut restored = lead("one");
    restored.restore_links(r);
    call(&mut restored, "follow_up");
    run(&mut AgentHub::default(), &mut restored);
    assert!(restored.asking());
    let mut failed = lead("one");
    failed.restore_links(r);
    failed.flow.send_one();
    assert!(failed.send_next(|_, _, _| false));
    assert_eq!(saved::Saved::load().sessions[0].reports, r.reports);
    let mut app = blank_app(false);
    app.agent.chat = lead("one");
    app.agent.chat.restore_links(r);
    let flow = &mut app.agent.chat.flow;
    assert!(flow.can_resume());
    assert!(flow.take_next().is_none());
    flow.enqueue("question".into(), vec![Input::Text("question".into())]);
    assert!(flow.take_next().is_none());
    assert_eq!(
        flow.waiting_for_test(),
        [r.reports[0].1.clone(), "question".into()]
    );
    let text = &r.reports[0].1;
    assert_eq!(report::summary(text).unwrap(), r.reports[0].0);
    app.press_agent_chat(super::super::ChatHit::RemoveNext);
    let flow = &mut app.agent.chat.flow;
    assert!(flow.can_resume());
    flow.send_one();
    assert_eq!(flow.take_next().unwrap().shown, "question");
    assert!(saved::Saved::load().sessions[0].reports.is_empty());
    saved::use_file_for_test(None);
}

#[test]
fn latest_skips_worker_and_saving_choices_keeps_original_mode() {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut app = crate::app::agent::hub::tests::opened(dir.path());
    app.sync_agent_folder();
    app.agent.chat.backend = Backend::Codex;
    app.agent.chat.session = Some("ordinary".into());
    saved::remember(&app.agent.chat, None);
    let mut h = AgentHub::default();
    let mut s = lead("one");
    s.dir = app.agent_cwd();
    s.saved_loaded = true;
    s.settings.entry(Backend::Codex).or_default().mode = Some("full".into());
    start(&mut h, &mut s);
    let mut w = h.parked.pop().unwrap();
    w.session = Some("thread".into());
    saved::remember(&w, None);
    assert_eq!(app.latest_agent_record().unwrap().session, "ordinary");
    app.agent.chat = w;
    app.save_agent_choices();
    let data = saved::Saved::load();
    assert_eq!(
        data.settings
            .iter()
            .find(|(b, _)| *b == Backend::Codex)
            .unwrap()
            .1
            .mode
            .as_deref(),
        Some("full")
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
fn delegation_frames() {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut app = blank_app(false);
    app.agent.chat.saved_loaded = true;
    app.show_agent_chat_tab();
    app.agent.chat.backend = Backend::Claude;
    app.config.agent.codex_path = Some(dir.path().join("missing").display().to_string());
    paint(&mut app);
    let more = ChatHit::Menu(MenuKind::More);
    app.press_agent_chat(more);
    assert!(
        app.agent
            .view
            .menu
            .as_ref()
            .unwrap()
            .items
            .first()
            .unwrap()
            .disabled
    );
    app.close_agent_menu();
    app.agent.chat = lead("one");
    app.agent.chat.saved_loaded = true;
    app.agent.chat.dir = app.agent_cwd();
    app.agent.chat.push(EntryKind::User, "修复登录超时");
    paint(&mut app);
    app.press_agent_chat(ChatHit::Lead);
    let item = app.agent.view.menu.as_ref().unwrap().items.first().unwrap();
    assert!(item.checked && !item.disabled);
    app.press_agent_chat(ChatHit::Pick(0));
    assert!(!app.agent.chat.links.leads);
    app.toggle_agent_leads();
    assert!(app.agent.chat.links.leads);
    app.agent.chat.links.unfinished = true;
    let items = app.agent.chat.more_items();
    assert!(items.first().unwrap().disabled);
    assert_eq!(items.first().unwrap().detail, t!("agent-lead-busy"));
    app.agent.chat.links.unfinished = false;
    let mut h = AgentHub::default();
    call(&mut app.agent.chat, "delegate");
    run(&mut h, &mut app.agent.chat);
    let s = &mut app.agent.chat;
    if let ApprovalKind::Delegation { text, .. } = &mut s.approvals[0].what {
        *text = "检查登录请求的超时设置。\n补充测试，验证重试逻辑。\n".repeat(60);
    }
    let allow = ChatHit::Approve(Decision::Allow);
    for (width, name) in [(480., "normal"), (280., "narrow")] {
        app.terminal.width = width;
        app.relayout();
        shoot_if_asked(&mut app, &format!("delegation-{name}"));
        assert!(app.agent_hit_rect(allow).is_some());
    }
    let super::super::DelegationScroll {
        card: rect, max, ..
    } = app.agent.view.delegation.clone().unwrap();
    assert!(max > 0.);
    assert!(app.agent.view.transcript.h > 100.);
    let before = app.agent.view.scroll;
    assert!(app.agent_chat_wheel(
        (rect.x + 4., rect.y + 4.),
        winit::event::MouseScrollDelta::LineDelta(0., -1.)
    ));
    assert_eq!(before, app.agent.view.scroll);
    assert!(app.agent.view.delegation.as_ref().unwrap().offset > 0.);
    app.agent.chat.approvals[0].id = Json::String("next".into());
    paint(&mut app);
    assert_eq!(app.agent.view.delegation.as_ref().unwrap().offset, 0.);
    let old = app.agent.chat.approvals[0].what.clone();
    if let ApprovalKind::Delegation { folder, .. } = &mut app.agent.chat.approvals[0].what {
        *folder = "folder/".repeat(300);
    }
    paint(&mut app);
    assert!(app.agent_hit_rect(allow).is_none());
    assert!(
        app.agent_hit_rect(ChatHit::Approve(Decision::Deny))
            .is_some()
    );
    app.agent.chat.approvals[0].what = old;
    app.agent.chat.approvals[0].id = Json::String("call".into());
    app.agent.chat.approve(Decision::Allow);
    run(&mut h, &mut app.agent.chat);
    let mut w = h.parked.pop().unwrap();
    let id = w.id;
    w.apply(Event::Text("检查登录请求".into()));
    let mut overview = Overview {
        sessions: vec![app.agent.chat.row(None)],
        ..Default::default()
    };
    {
        let mut hub = app.link.shared.agents.borrow_mut();
        hub.parked.push(w);
        hub.set_overview(overview.clone());
    }
    // 指挥本身空闲，侧栏也没打开，只有任务卡片需要计时。
    assert!(!app.agent.chat.busy());
    assert!(!app.agent_tasks_shown());
    paint(&mut app);
    assert!(app.agent.elapsed_at.is_some());
    app.show_agent_tasks();
    for (width, name) in [(480., "normal"), (280., "narrow")] {
        app.terminal.width = width;
        app.panels.sidebar.width = if width < 300. { 200. } else { 315. };
        app.relayout();
        shoot_if_asked(&mut app, &format!("worker-{name}"));
        assert!(app.agent_hit_rect(ChatHit::OpenWorker(1)).is_some());
    }
    let lines = app.agent_session_lines();
    assert!(
        matches!(lines.as_slice(),[Line::Project{count:2,..},Line::Live(_),Line::Live(w)] if w.nested)
    );
    app.open_agent_line(&lines[0]);
    assert!(
        matches!(app.agent_session_lines().as_slice(),[Line::Project{count:2,..},Line::Live(w)] if !w.nested)
    );

    app.agent.tasks.search.set_text("登录超时");
    assert_eq!(
        app.agent_session_lines()
            .iter()
            .filter(|l| l.is_session())
            .count(),
        1
    );
    app.agent.tasks.search.set_text("");
    overview.sessions[0].state = TaskState::Asking;
    app.link.shared.agents.borrow_mut().set_overview(overview);
    assert!(matches!(
        app.agent_session_lines().as_slice(),
        [Line::Asking(1), Line::Live(_), Line::Live(w), ..] if w.nested && w.row.id == id
    ));
    app.press_agent_chat(ChatHit::StopWorker(id));
    assert_eq!(
        app.link.shared.agents.borrow_mut().take_actions(),
        [TaskAction::Stop { id }]
    );
    paint(&mut app);
    let r = app.agent_hit_rect(ChatHit::OpenWorker(1)).unwrap();
    let (x, y) = (r.x + r.w / 2., r.y + r.h / 2.);
    assert!(app.click_agent_chat(x, y));
    assert_eq!(app.agent.chat.id, id);
    assert_eq!(app.agent.chat.lead_badge(), Some(ChatHit::BackToLead));
    saved::use_file_for_test(None);
}

#[test]
fn worker_cards_follow_the_same_task_across_rounds_and_removal() {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut app = blank_app(false);
    app.agent.chat = lead("one");
    assert!(!app.delegation_dirty());
    app.git.status = Some(winc_editor::git::Status {
        entries: vec![winc_editor::git::Entry {
            path: app.agent.chat.dir.join("a"),
            from: None,
            staged: None,
            unstaged: Some(winc_editor::git::Change::Modified),
            is_dir: false,
        }],
        ..Default::default()
    });
    assert!(app.delegation_dirty());
    let mut h = AgentHub::default();
    start(&mut h, &mut app.agent.chat);
    app.agent.chat.push(EntryKind::Agent, "review");
    let update = |app: &App, w: &Session, state| {
        let mut row = w.row(None);
        row.state = state;
        app.link.shared.agents.borrow_mut().set_overview(Overview {
            sessions: vec![row],
            ..Default::default()
        });
        let mut cards = app.work_cards();
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].at, 0);
        cards.remove(0)
    };
    let w = &mut h.parked[0];
    w.session = Some("thread".into());
    saved::remember(w, None);
    assert!(
        update(&app, w, TaskState::Running)
            .state
            .contains(t!("agent-tasks-running"))
    );
    assert!(
        update(&app, w, TaskState::Asking)
            .state
            .contains(t!("agent-tasks-asking"))
    );
    finish(w);
    assert_eq!(
        update(&app, w, TaskState::Idle).state,
        t!("agent-tasks-done")
    );
    call(&mut app.agent.chat, "follow_up");
    run(&mut h, &mut app.agent.chat);
    let w = &mut h.parked[0];
    assert!(update(&app, w, TaskState::Running).counts.contains('1'));
    w.stop();
    assert_eq!(
        update(&app, w, TaskState::Idle).state,
        t!("agent-chat-interrupted")
    );
    app.link
        .shared
        .agents
        .borrow_mut()
        .set_overview(Overview::default());
    app.agent.chat.entries.clear();
    app.agent
        .chat
        .apply(Event::History(vec![alula_agent::chat::Past::User(
            "重新载入".into(),
        )]));
    assert!(app.agent.chat.links.positions.is_empty());
    app.refresh_agent_records();
    assert_eq!(app.work_cards()[0].at, app.agent.chat.entries.len());
    saved::forget(Backend::Codex, "thread");
    app.refresh_agent_records();
    assert!(app.work_cards().is_empty());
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

#[test]
fn finished_tasks_and_dirty_rework() {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut app = blank_app(false);
    app.agent.chat.saved_loaded = true;
    app.show_agent_chat_tab();
    app.terminal.width = 480.;
    app.relayout();
    app.agent.chat = lead("one");
    app.agent.chat.saved_loaded = true;
    app.agent.chat.dir = app.agent_cwd();
    app.agent
        .chat
        .push(EntryKind::User, "修复登录超时，再检查重试逻辑。");
    let mut h = AgentHub::default();
    start(&mut h, &mut app.agent.chat);
    finish(&mut h.parked[0]);
    let w = h.parked[0].links.worker.as_mut().unwrap();
    w.title = "修复登录超时".into();
    w.files.push("login.rs".into());
    w.left = 0;
    call(&mut app.agent.chat, "delegate");
    run(&mut h, &mut app.agent.chat);
    h.parked[1].end_worker("failed");
    h.parked[1].links.worker.as_mut().unwrap().title = "检查重试逻辑".into();
    let rows = h.parked.iter().map(|s| s.row(None)).collect();
    app.link.shared.agents.borrow_mut().set_overview(Overview {
        sessions: rows,
        ..Default::default()
    });
    assert!(app.work_cards()[1].counts.is_empty());
    assert!(!app.work_cards()[0].counts.contains('0'));
    app.agent.chat.flow.drop_waiting();
    shoot_if_asked(&mut app, "worker-results");
    assert!(app.agent.elapsed_at.is_none());
    app.git.status = Some(winc_editor::git::Status {
        entries: vec![winc_editor::git::Entry {
            path: app.agent.chat.dir.join("login.rs"),
            from: None,
            staged: None,
            unstaged: Some(winc_editor::git::Change::Modified),
            is_dir: false,
        }],
        ..Default::default()
    });
    call(&mut app.agent.chat, "follow_up");
    run(&mut h, &mut app.agent.chat);
    if let ApprovalKind::Delegation { text, .. } = &mut app.agent.chat.approvals[0].what {
        *text = "请补上超时后的重试测试。\n保留现有的登录流程。".into();
    }
    shoot_if_asked(&mut app, "delegation-rework");
    assert!(
        app.agent_hit_rect(ChatHit::Approve(Decision::Allow))
            .is_some()
    );
    saved::use_file_for_test(None);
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

pub(super) fn git_at(dir: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn project() -> (tempfile::TempDir, App, Session) {
    let tmp = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(tmp.path().join("chat.json")));
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(repo.join("src")).unwrap();
    git_at(&repo, &["init", "-q"]);
    std::fs::write(repo.join("src/file"), "base").unwrap();
    git_at(&repo, &["add", "."]);
    git_at(&repo, &["commit", "-qm", "base"]);
    std::fs::write(repo.join("src/file"), "dirty").unwrap();
    std::fs::write(repo.join("src/new"), "new").unwrap();
    let mut app = App::for_test(Default::default(), Default::default());
    app.config.agent.codex_path = Some(tmp.path().join("missing-codex").display().to_string());
    let mut s = lead("first");
    s.dir = repo.join("src");
    s.links.trusted = true;
    s.links.plan = Some(app.tree_plan(&s, &app.agent_settings()));
    (tmp, app, s)
}

fn tree_call(s: &mut Session) {
    s.host_call(
        Json::Null,
        "delegate".into(),
        Json::parse(r#"{"place":"worktree","title":"Fix login","task":"change login"}"#).unwrap(),
    );
}

#[test]
fn parallel_limit_rechecks_across_leads_and_allows_here() {
    let (_tmp, app, mut s) = project();
    let mut h = AgentHub::default();
    let mut other = lead("second");
    other.dir.clone_from(&s.dir);
    other.links.plan = Some(app.tree_plan(&other, &app.agent_settings()));
    tree_call(&mut other);
    run(&mut h, &mut other);
    assert!(other.asking());
    tree_call(&mut s);
    tree_call(&mut s);
    run(&mut h, &mut s);
    assert_eq!(h.parked.len(), 2);
    assert_ne!(h.parked[0].dir, h.parked[1].dir);
    assert_ne!(h.parked[0].task, h.parked[1].task);
    assert!(!result(&mut s).unwrap().contains("edit files"));
    tree_call(&mut s);
    call(&mut s, "delegate");
    run(&mut h, &mut s);
    assert!(result(&mut s).unwrap().contains("edit files"));
    assert_eq!(h.active(), 4);
    other.approve(Decision::Allow);
    run(&mut h, &mut other);
    assert!(result(&mut other).unwrap_err().contains("Wait"));
    tree_call(&mut s);
    run(&mut h, &mut s);
    assert!(result(&mut s).unwrap_err().contains("Wait"));
    assert_eq!(h.parked.len(), 4);
    saved::use_file_for_test(None);
}

#[test]
fn dirty_tree_setup_consent_retry_and_saved_follow_up() {
    let (tmp, mut app, mut s) = project();
    let repo = tmp.path().join("repo");
    std::fs::create_dir(repo.join(".winc")).unwrap();
    std::fs::write(
        repo.join(".winc/run.json"),
        r#"{"configurations":[{"name":"agent-setup","command":"exit 17"}]}"#,
    )
    .unwrap();
    s.links.plan = Some(app.tree_plan(&s, &app.agent_settings()));
    let mut h = AgentHub::default();
    tree_call(&mut s);
    run(&mut h, &mut s);
    assert!(
        matches!(&s.approvals[0].what,ApprovalKind::Delegation{text,worktree:true,..} if text.contains("exit 17"))
    );
    s.approve(Decision::Allow);
    run(&mut h, &mut s);
    let mut w = h.parked.pop().unwrap();
    assert_eq!(
        w.flow.waiting_for_test(),
        [format!("{PREAMBLE}\n\nFix login\n\nchange login")]
    );
    let first = w.task.as_ref().unwrap().branch.clone();
    assert!(first.starts_with("agent/fix-login"));
    git_at(&repo, &["branch", &first]);
    app.start_delegated_tree(&mut w, &app.agent_settings(), None);
    assert_eq!(w.task_state(), TaskState::Preparing);
    assert!(app.approved_agent_setup(&repo).is_some());
    w.poll_prep();
    assert_eq!(
        w.setup_state(),
        Some(crate::app::agent::tasks::SetupState::Stuck),
        "{:?}",
        w.entries
    );
    assert!(w.dir.ends_with("src"));
    assert_eq!(
        std::fs::read_to_string(w.dir.join("file")).unwrap(),
        "dirty"
    );
    assert_eq!(std::fs::read_to_string(w.dir.join("new")).unwrap(), "new");
    let task = w.task.clone().unwrap();
    assert_ne!(task.branch, first);
    assert_eq!(task.base, git_at(&w.dir, &["rev-parse", "HEAD"]).trim());
    assert_eq!(w.links.reports.len(), 1);
    assert!(
        w.links.reports[0]
            .2
            .contains(&format!("git diff {}", task.base))
    );
    w.poll_prep();
    assert_eq!(w.links.reports.len(), 1);
    let reports = std::mem::take(&mut w.links.reports);
    w.links.blocked = true;
    w.flow.failed = false;
    settle(&mut vec![&mut w], &mut Vec::new(), true, |_| {
        panic!("未选择重试或跳过")
    });
    assert!(!w.links.blocked && !w.flow.waiting.is_empty());
    w.links.reports = reports;
    app.agent.chat = w;
    app.retry_agent_setup();
    assert!(app.agent.chat.worker_running());
    app.agent.chat.poll_prep();
    assert_eq!(app.agent.chat.links.reports.len(), 2);
    app.skip_agent_setup();
    let w = &mut app.agent.chat;
    assert_eq!(w.links.reports.len(), 3);
    assert!(!w.worker_running());
    let restored = s.saved_worker("first", 1).unwrap();
    assert_eq!(restored.dir, w.dir);
    assert_eq!(restored.task, w.task);
    call(&mut s, "follow_up");
    run(&mut h, &mut s);
    assert!(result(&mut s).is_ok());
    assert_eq!(h.parked[0].dir, w.dir);
    let root = w.dir.parent().unwrap().to_owned();
    h.parked.clear();
    git_at(
        &repo,
        &["worktree", "remove", "--force", root.to_str().unwrap()],
    );
    call(&mut s, "follow_up");
    run(&mut h, &mut s);
    assert!(result(&mut s).unwrap_err().contains("gone"));
    saved::use_file_for_test(None);
}

#[test]
fn preparation_failure_stop_and_restart_report_once() {
    for how in ["fail", "stop", "restart"] {
        let (tmp, mut app, mut s) = project();
        let mut h = AgentHub::default();
        tree_call(&mut s);
        run(&mut h, &mut s);
        let w = &mut h.parked[0];
        let target = w.dir.clone();
        let repo = tmp.path().join("repo");
        if how == "fail" {
            std::fs::write(
                repo.join(".git/MERGE_HEAD"),
                git_at(&repo, &["rev-parse", "HEAD"]),
            )
            .unwrap();
        }
        app.start_delegated_tree(w, &app.agent_settings(), None);
        assert!(w.active());
        match how {
            "restart" => {
                recover();
                recover();
                let restored = s.saved_worker("first", 1).unwrap();
                assert_eq!(restored.dir, w.dir);
                assert!(!restored.active());
                let mut restarted = AgentHub::default();
                restarted.restore_unopened_trees(&s);
                assert_eq!(restarted.parked.len(), 1);
                assert_eq!(restarted.parked[0].task, w.task);
                assert!(!restarted.parked[0].active());
            }
            "stop" => {
                w.stop_worker();
                w.stop_worker();
                w.poll_prep();
                assert!(!w.active());
                assert_eq!(w.links.reports.len(), 1);
            }
            _ => {
                w.poll_prep();
                w.poll_prep();
                assert!(!w.active());
                assert_eq!(w.links.reports.len(), 1);
                assert!(w.links.reports[0].2.contains("use here"));
                assert!(!target.exists());
                assert!(!w.in_tree());
                assert!(git_at(&repo, &["branch", "--list", "agent/*"]).is_empty());
            }
        }
        assert_eq!(saved::Saved::load().sessions[0].reports.len(), 1);
        saved::use_file_for_test(None);
    }
}

#[test]
fn parked_lead_uses_linked_tree_and_keeps_worker_nested() {
    let (tmp, mut app, mut s) = project();
    let repo = tmp.path().join("repo");
    let linked = tmp.path().join("linked");
    git_at(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "linked",
            linked.to_str().unwrap(),
        ],
    );
    std::fs::write(linked.join("src/file"), "linked").unwrap();
    s.dir = linked.join("src");
    s.links.plan = None;
    tree_call(&mut s);
    app.link.shared.agents.borrow_mut().park(s);
    app.prepare_parked_calls(&app.agent_settings());
    {
        let mut h = app.link.shared.agents.borrow_mut();
        let mut added = vec![];
        settle(&mut h.parked.iter_mut().collect(), &mut added, true, |_| {
            true
        });
        h.parked.extend(added);
    }
    app.start_delegated_trees(&app.agent_settings(), None);
    let mut hub = app.link.shared.agents.borrow_mut();
    assert_eq!(hub.parked.len(), 2);
    let w = &mut hub.parked[1];
    let id = w.id;
    assert_eq!(w.task_state(), TaskState::Preparing);
    assert!(winc_editor::same_folder(
        &w.task.as_ref().unwrap().repo,
        &repo
    ));
    assert_eq!(
        std::fs::read_to_string(w.dir.join("file")).unwrap(),
        "linked"
    );
    hub.set_overview(Overview::default());
    drop(hub);
    // 停放的项目默认折叠，展开后才能看到空闲的指挥会话。
    let lines = app.agent_session_lines();
    let project = lines
        .iter()
        .find(|line| matches!(line, Line::Project { count: 2, .. }))
        .unwrap();
    if matches!(project, Line::Project { open: false, .. }) {
        app.open_agent_line(project);
    }
    assert!(
        app.agent_session_lines()
            .iter()
            .any(|line| matches!(line,Line::Live(l) if l.row.id==id && l.nested))
    );
    let mut hub = app.link.shared.agents.borrow_mut();
    let w = &mut hub.parked[1];
    w.poll_prep();
    assert!(!w.active());
    w.session = Some("codex".into());
    saved::remember(w, None);
    let restored = hub.parked[0].saved_worker("first", 1).unwrap();
    assert_eq!(restored.task, hub.parked[1].task);
    assert_eq!(restored.dir, hub.parked[1].dir);
    saved::use_file_for_test(None);
}

#[test]
fn refuses_invalid_repository_and_cleans_failed_add() {
    let (tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    s.dir = tmp.path().to_owned();
    s.links.plan = Some(app.tree_plan(&s, &app.agent_settings()));
    tree_call(&mut s);
    run(&mut h, &mut s);
    assert!(result(&mut s).unwrap_err().contains("here"));
    assert!(h.parked.is_empty());
    let repo = tmp.path().join("repo");
    s.dir = repo.clone();
    let plan = app.tree_plan(&s, &app.agent_settings()).unwrap();
    std::fs::write(&plan.parent, "occupied").unwrap();
    s.links.plan = Some(Ok(plan));
    tree_call(&mut s);
    run(&mut h, &mut s);
    let w = &mut h.parked[0];
    let target = w.dir.clone();
    app.start_delegated_tree(w, &app.agent_settings(), None);
    w.poll_prep();
    assert!(!w.active() && w.task.is_none() && !target.exists());
    assert!(!w.in_tree());
    assert!(!w.links.reports[0].2.contains("Worktree target"));
    assert_eq!(w.links.reports.len(), 1);
    assert!(git_at(&repo, &["branch", "--list", "agent/*"]).is_empty());
    for _ in 0..2 {
        call(&mut s, "status");
        run(&mut h, &mut s);
        assert!(!result(&mut s).unwrap().contains("Worktree target"));
        call(&mut s, "follow_up");
        run(&mut h, &mut s);
        assert!(result(&mut s).unwrap_err().contains("never created"));
        h.parked.clear();
        let restored = s.saved_worker("first", 1).unwrap();
        assert!(!restored.in_tree() && restored.task.is_none());
    }
    saved::use_file_for_test(None);
}

fn manual_worker(
    s: &mut Session,
    h: &mut AgentHub,
) -> (std::sync::mpsc::Sender<Step>, winc_editor::format::Cancel) {
    tree_call(s);
    run(h, s);
    result(s).unwrap();
    let w = &mut h.parked[0];
    w.links.pending.take().unwrap();
    w.manual_prep()
}

#[test]
fn stop_before_snapshot_leaves_a_removable_row() {
    let (tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let (send, cancel) = manual_worker(&mut s, &mut h);
    let w = &mut h.parked[0];
    let root = w
        .links
        .worker
        .as_ref()
        .unwrap()
        .tree_root()
        .unwrap()
        .to_owned();
    w.interrupt_turn();
    assert!(cancel.is_cancelled() && !w.worker_running());
    assert_eq!(w.links.reports.len(), 1);
    assert!(!w.links.reports[0].2.contains(root.to_str().unwrap()));
    let id = w.id;
    let mut hub = app.link.shared.agents.borrow_mut();
    hub.park(h.parked.pop().unwrap());
    hub.set_overview(Overview::default());
    drop(hub);
    assert!(!app.agent_task_menu(id).iter().any(|e| matches!(
        e,
        MenuEntry::Item(MenuCommand::AgentTask(TaskCommand::Remove), true)
    )));
    send.send(Step::Failed("cancelled".into())).unwrap();
    let mut hub = app.link.shared.agents.borrow_mut();
    let w = &mut hub.parked[0];
    w.poll_prep();
    assert!(w.task.is_none() && !w.in_tree() && !w.active());
    assert_ne!(w.dir, root);
    assert!(!root.exists());
    assert!(git_at(&tmp.path().join("repo"), &["branch", "--list", "agent/*"]).is_empty());
    assert_eq!(w.links.reports.len(), 1);
    hub.set_overview(Overview::default());
    drop(hub);
    assert!(app.agent_task_menu(id).iter().any(|e| matches!(
        e,
        MenuEntry::Item(MenuCommand::AgentTask(TaskCommand::Delete), true)
    )));
    app.run_agent_task_menu(MenuCommand::AgentTask(TaskCommand::Delete), id);
    app.press_alert_for_test(t!("agent-session-menu-remove"));
    assert!(!app.link.shared.agents.borrow().parked().any(|w| w.id == id));
    let restored = s.saved_worker("first", 1).unwrap();
    assert!(!restored.in_tree());
    assert!(restored.check_tree().unwrap_err().contains("never created"));
    assert_eq!(saved::Saved::load().sessions[0].reports.len(), 1);
    saved::use_file_for_test(None);
}

#[test]
fn stop_drains_late_snapshot_and_setup_without_starting_codex() {
    for setup in [false, true] {
        let (tmp, _app, mut s) = project();
        let mut h = AgentHub::default();
        let (send, cancel) = manual_worker(&mut s, &mut h);
        let w = &mut h.parked[0];
        let root = w
            .links
            .worker
            .as_ref()
            .unwrap()
            .tree_root()
            .unwrap()
            .to_owned();
        let repo = tmp.path().join("repo");
        let branch = "agent/fix-login-alt2";
        let base = git_at(&repo, &["rev-parse", "HEAD"]).trim().to_owned();
        let made = || {
            git_at(
                &repo,
                &[
                    "worktree",
                    "add",
                    "-q",
                    "-b",
                    branch,
                    root.to_str().unwrap(),
                    &base,
                ],
            );
            send.send(Step::Snapshot(branch.into(), base.clone(), root.clone()))
                .unwrap();
            send.send(Step::Made(String::new())).unwrap();
        };
        if setup {
            made();
            send.send(Step::Command("setup".into())).unwrap();
            w.poll_prep();
            assert!(w.setup_state().is_some());
        }
        w.stop_worker();
        assert!(cancel.is_cancelled() && !w.worker_running() && w.prep.is_some());
        assert_eq!(w.links.reports.len(), 1);
        if !setup {
            made();
        }
        call(&mut s, "follow_up");
        run(&mut h, &mut s);
        assert!(result(&mut s).unwrap_err().contains("not finished"));
        let w = &mut h.parked[0];
        w.poll_prep();
        assert!(w.check_tree().is_err());
        if setup {
            send.send(Step::Done(alula_agent::chat::ToolOutcome {
                exit: None,
                status: "interrupted".into(),
                output: String::new(),
            }))
            .unwrap();
        } else {
            send.send(Step::Ready).unwrap();
        }
        w.poll_prep();
        assert!(w.prep.is_none() && !w.active() && w.chat.is_none() && !w.flow.failed);
        assert_eq!(w.dir, root);
        assert_eq!(w.task.as_ref().unwrap().branch, branch);
        assert_eq!(w.task.as_ref().unwrap().base, base);
        w.check_tree().unwrap();
        let restored = s.saved_worker("first", 1).unwrap();
        assert_eq!(restored.task, w.task);
        assert_eq!(restored.dir, root);
        restored.check_tree().unwrap();
        let data = saved::Saved::load();
        assert_eq!(data.sessions[0].reports.len(), 1);
        call(&mut s, "status");
        run(&mut h, &mut s);
        let status = result(&mut s).unwrap();
        assert!(status.contains(branch) && status.contains(&base));
        call(&mut s, "follow_up");
        run(&mut h, &mut s);
        assert!(s.asking());
        saved::use_file_for_test(None);
    }
}

fn ready_tree(app: &mut App, h: &mut AgentHub, s: &mut Session) -> PathBuf {
    tree_call(s);
    run(h, s);
    result(s).unwrap();
    let n = h.parked.len();
    let w = h.parked.last_mut().unwrap();
    app.start_delegated_tree(w, &app.agent_settings(), None);
    w.poll_prep();
    w.check_tree().unwrap();
    w.session = Some(format!("thread{n}"));
    w.flow.failed = false;
    w.flow.drop_waiting();
    saved::remember(w, None);
    w.dir.clone()
}

fn step(app: &mut App, h: &mut AgentHub, s: &mut Session, mut windows: Windows) {
    for w in &mut h.parked {
        windows.advance(w, true, false);
    }
    run(h, s);
    for w in &mut h.parked {
        windows.start(w);
    }
    windows.dispatch(app);
}

fn steps(app: &mut App, h: &mut AgentHub, s: &mut Session, n: usize) {
    for _ in 0..n {
        step(app, h, s, Windows::default());
    }
}

#[test]
fn integrate_dirty_checkout_and_resume() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    let state = |p: &std::path::Path| {
        [
            git_at(p, &["rev-parse", "HEAD"]),
            git_at(p, &["branch", "--show-current"]),
            git_at(p, &["ls-files", "--stage"]),
            git_at(p, &["stash", "list"]),
        ]
    };
    let before = state(&s.dir);
    std::fs::write(dir.join("file"), "merged").unwrap();
    std::fs::write(dir.join("added"), "created").unwrap();
    std::fs::remove_file(dir.join("new")).unwrap();
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 4);
    let answer = result(&mut s).unwrap();
    assert!(
        answer.contains("3 changed") && answer.contains("cd "),
        "{answer}"
    );
    assert_eq!(state(&s.dir), before);
    assert_eq!(std::fs::read(s.dir.join("file")).unwrap(), b"merged");
    assert_eq!(std::fs::read(s.dir.join("added")).unwrap(), b"created");
    assert!(!s.dir.join("new").exists() && !dir.exists());
    assert!(git_at(&s.dir, &["for-each-ref", "refs/winc", "refs/heads/agent"]).is_empty());
    saved::forget_dir(dir.parent().unwrap());
    h.parked.clear();
    call(&mut s, "integrate");
    run(&mut h, &mut s);
    assert!(result(&mut s).unwrap_err().contains("already integrated"));
    call(&mut s, "follow_up");
    run(&mut h, &mut s);
    result(&mut s).unwrap();
    let w = &h.parked[0];
    assert_eq!(w.record_id(), Some("thread1"));
    assert_eq!(w.dir, s.dir);
    assert!(w.task.is_none() && !w.in_tree());
    saved::use_file_for_test(None);
}

#[test]
fn integration_batch_conflicts_and_rework() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let one = ready_tree(&mut app, &mut h, &mut s);
    let two = ready_tree(&mut app, &mut h, &mut s);
    std::fs::write(one.join("file"), "first\n").unwrap();
    std::fs::write(two.join("file"), "second\n").unwrap();
    let second = |s: &mut Session, name: &str| {
        s.host_call(
            Json::Null,
            name.into(),
            Json::parse(r#"{"id":2,"message":"resolve"}"#).unwrap(),
        )
    };
    call(&mut s, "integrate");
    second(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 6);
    let reply = result(&mut s).unwrap();
    assert!(reply.contains("Conflict markers"), "{reply}");
    assert!(result(&mut s).is_ok());
    assert_eq!(
        std::fs::read_to_string(s.dir.join("file")).unwrap().trim(),
        "first"
    );
    assert!(
        std::fs::read_to_string(two.join("file"))
            .unwrap()
            .contains("<<<<<<<")
    );
    second(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 2);
    result(&mut s).unwrap_err();
    second(&mut s, "follow_up");
    run(&mut h, &mut s);
    result(&mut s).unwrap();
    std::fs::write(two.join("file"), "both").unwrap();
    finish(&mut h.parked[1]);
    assert!(
        h.parked[1]
            .links
            .reports
            .last()
            .unwrap()
            .2
            .contains("Review the conflict resolution")
    );
    let restored = s.saved_worker("first", 2).unwrap();
    let status = restored.links.worker.as_ref().unwrap().status(false);
    assert!(status.contains("Review the conflict resolution") && !status.contains("Use follow_up"));
    h.parked[1] = restored;
    second(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 4);
    result(&mut s).unwrap();
    assert_eq!(std::fs::read(s.dir.join("file")).unwrap(), b"both");
    assert_eq!(h.parked[1].links.worker.as_ref().unwrap().used, 1);
    assert!(!two.exists());
    saved::use_file_for_test(None);
}

#[test]
fn integration_guards_and_cancellation() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    std::fs::write(dir.join("file"), "merged").unwrap();
    for p in [dir.join("new"), s.dir.join("file")] {
        call(&mut s, "integrate");
        steps(&mut app, &mut h, &mut s, 1);
        let mut other = App::for_test(Default::default(), Default::default());
        other.editor.open(&p);
        other.run(winc_editor::Command::Insert("mine".into()));
        let mut windows = Windows::default();
        windows.inspect(&other);
        step(&mut app, &mut h, &mut s, windows);
        assert!(result(&mut s).unwrap_err().contains("Unsaved"));
    }
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 1);
    assert!(h.parked[0].links.blocked);
    for name in ["delegate", "follow_up"] {
        call(&mut s, name);
        run(&mut h, &mut s);
        assert!(result(&mut s).unwrap_err().contains("Integration"));
    }
    s.cancel_calls();
    steps(&mut app, &mut h, &mut s, 1);
    assert!(!h.parked[0].links.blocked);
    assert_eq!(std::fs::read(s.dir.join("file")).unwrap(), b"dirty");
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 2);
    s.cancel_calls();
    saved::forget(Backend::Claude, "first");
    Windows::default().advance(&mut h.parked[0], false, true);
    assert_eq!(std::fs::read(s.dir.join("file")).unwrap(), b"merged");
    let restored = s.saved_worker("first", 1).unwrap();
    assert!(restored.links.worker.as_ref().unwrap().integrated);
    assert_eq!(restored.dir, s.dir);
    saved::use_file_for_test(None);
}

#[test]
fn integration_linked_old_record_restart_and_cleanup() {
    let (tmp, mut app, mut s) = project();
    let repo = tmp.path().join("repo");
    let linked = tmp.path().join("linked");
    git_at(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "linked",
            linked.to_str().unwrap(),
        ],
    );
    s.dir = linked.join("src");
    s.links.plan = Some(app.tree_plan(&s, &app.agent_settings()));
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    let w = &mut h.parked[0];
    w.links
        .worker
        .as_mut()
        .unwrap()
        .tree
        .as_mut()
        .unwrap()
        .target = None;
    w.persist_worker();
    std::fs::write(dir.join("file"), "combined").unwrap();
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 2);
    // 写完未保存，重启后按旧记录重试。
    h.parked.clear();
    s.cancel_calls();
    let mut w = s.saved_worker("first", 1).unwrap();
    assert!(w.begin_integration(None, &[], &[], None, None).unwrap());
    h.parked.push(w);
    steps(&mut app, &mut h, &mut s, 2);
    let mut windows = Windows::default();
    windows.open.push(dir.clone());
    step(&mut app, &mut h, &mut s, windows);
    assert_eq!(std::fs::read(repo.join("src/file")).unwrap(), b"dirty");
    assert_eq!(std::fs::read(s.dir.join("file")).unwrap(), b"combined");
    let w = s.saved_worker("first", 1).unwrap();
    assert_eq!(w.dir, s.dir);
    let worker = w.links.worker.unwrap();
    assert!(worker.integrated && worker.status(false).contains("Cleanup pending"));
    let cleanup = worker.cleanup.unwrap();
    std::fs::write(dir.join("file"), "later").unwrap();
    let retry = |app: &mut App| {
        let mut windows = Windows::default();
        let Some(integrate::Phase::Cleaning(rx)) = windows.clean(w.id, cleanup.clone()) else {
            panic!()
        };
        windows.dispatch(app);
        rx.recv().unwrap()
    };
    assert!(retry(&mut app).is_err());
    assert_eq!(std::fs::read(dir.join("file")).unwrap(), b"later");
    std::fs::write(dir.join("file"), "combined").unwrap();
    assert!(retry(&mut app).is_ok());
    assert!(!dir.exists());
    saved::use_file_for_test(None);
}

#[test]
fn integration_refusals() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let refuse = |h: &mut AgentHub, s: &mut Session, why: &str| {
        call(s, "integrate");
        run(h, s);
        let reason = result(s).unwrap_err();
        assert!(reason.contains(why), "{reason}");
    };
    refuse(&mut h, &mut s, "Unknown");
    call(&mut s, "delegate");
    run(&mut h, &mut s);
    result(&mut s).unwrap();
    refuse(&mut h, &mut s, "here task");
    let dir = ready_tree(&mut app, &mut h, &mut s);
    let w = &mut h.parked[1];
    let reply = integrate::Reply::default();
    let begin = |w: &mut Session| {
        w.begin_integration(None, &[], &[], Some(&reply), None)
            .unwrap_err()
    };
    assert!(
        w.begin_integration(None, &[(s.dir.clone(), false)], &[], Some(&reply), None)
            .unwrap_err()
            .contains("running")
    );
    let mut consent = lead("consent");
    call(&mut consent, "delegate");
    run(&mut AgentHub::default(), &mut consent);
    w.approvals = consent.approvals;
    assert!(begin(w).contains("answer"));
    w.approvals.clear();
    w.begin_worker();
    assert!(begin(w).contains("running"));
    finish(w);
    let task = w.task.take();
    assert!(begin(w).contains("base"));
    w.task = task;
    w.links.worker.as_mut().unwrap().tree_failed = true;
    assert!(begin(w).contains("never created"));
    w.links.worker.as_mut().unwrap().tree_failed = false;
    w.links
        .worker
        .as_mut()
        .unwrap()
        .tree
        .as_mut()
        .unwrap()
        .target = None;
    saved::forget(Backend::Claude, "first");
    assert!(begin(w).contains("checkout"));
    assert_eq!(std::fs::read(dir.join("file")).unwrap(), b"dirty");
    assert_eq!(std::fs::read(s.dir.join("file")).unwrap(), b"dirty");
    saved::use_file_for_test(None);
}

#[test]
fn integration_busy_checkout_and_queue() {
    let (tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    tree_call(&mut s);
    run(&mut h, &mut s);
    result(&mut s).unwrap();
    call(&mut s, "integrate");
    run(&mut h, &mut s);
    assert!(result(&mut s).unwrap_err().contains("preparation"));
    let w = &mut h.parked[0];
    app.start_delegated_tree(w, &app.agent_settings(), None);
    w.poll_prep();
    w.flow.drop_waiting();
    w.flow.failed = false;
    let dir = w.dir.clone();
    let repo = tmp.path().join("repo");
    for busy in ["MERGE_HEAD", "rebase-merge"] {
        let path = repo.join(".git").join(busy);
        if busy.starts_with("rebase") {
            std::fs::create_dir(&path).unwrap();
        } else {
            std::fs::write(&path, "").unwrap();
        }
        call(&mut s, "integrate");
        steps(&mut app, &mut h, &mut s, 2);
        assert!(result(&mut s).unwrap_err().contains("Git"));
        if busy.starts_with("rebase") {
            std::fs::remove_dir(path).unwrap();
        } else {
            std::fs::remove_file(path).unwrap();
        }
    }
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 1);
    let w = &mut h.parked[0];
    w.queue_for_test("next");
    assert!(!w.send_waiting());
    steps(&mut app, &mut h, &mut s, 3);
    assert!(result(&mut s).unwrap().contains("No changes"));
    assert!(!h.parked[0].links.blocked && !dir.exists());
    assert_eq!(h.parked[0].flow.waiting_for_test(), ["next"]);
    assert!(h.parked[0].send_next(|s, _, _| s.dir == repo.join("src")));
    assert!(h.parked[0].worker_running());
    saved::use_file_for_test(None);
}

#[test]
fn nested_running_checkout_is_independent() {
    for ignored in [false, true] {
        let (tmp, mut app, mut s) = project();
        let root = tmp.path().join("repo");
        if ignored {
            std::fs::write(root.join(".gitignore"), ".worktrees/\n").unwrap();
        }
        s.links.plan.as_mut().unwrap().as_mut().unwrap().parent = root.join(".worktrees/repo");
        let mut h = AgentHub::default();
        let other = ready_tree(&mut app, &mut h, &mut s);
        std::fs::write(other.join("private"), "other").unwrap();
        h.parked[0].begin_worker();
        let dir = ready_tree(&mut app, &mut h, &mut s);
        assert!(!dir.parent().unwrap().join(".worktrees").exists());
        std::fs::write(dir.join("file"), "merged").unwrap();
        assert!(
            h.parked[1]
                .begin_integration(None, &[(other.clone(), true)], &[], None, None)
                .unwrap()
        );
        steps(&mut app, &mut h, &mut s, 1);
        assert!(h.parked[0].worker_running() && !h.parked[0].links.blocked);
        steps(&mut app, &mut h, &mut s, 3);
        assert!(!dir.exists());
        assert_eq!(std::fs::read(s.dir.join("file")).unwrap(), b"merged");
        assert_eq!(std::fs::read(other.join("private")).unwrap(), b"other");
        saved::use_file_for_test(None);
    }
}

fn menu_has(menu: &[MenuEntry], cmd: TaskCommand, on: bool) -> bool {
    menu.iter().any(|e|matches!(e,MenuEntry::Item(MenuCommand::AgentTask(c),enabled) if *c==cmd && *enabled==on))
}

fn worker_menu(app: &App, w: &Session) -> Vec<MenuEntry> {
    app.link.shared.agents.borrow_mut().set_overview(Overview {
        sessions: vec![w.row(None)],
        ..Default::default()
    });
    app.agent_task_menu(w.id)
}

#[test]
fn saved_menu_integrates_without_lead_and_retries_cleanup() {
    use super::super::records::{SessionCommand, SessionTarget};
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    h.parked[0].begin_worker();
    h.parked[0].mark_interrupted();
    h.parked[0].end_worker("interrupted");
    std::fs::write(dir.join("file"), "manual").unwrap();
    drop(h);
    saved::forget(Backend::Claude, "first");
    let target = SessionTarget {
        backend: Backend::Codex,
        session: "thread1".into(),
    };
    app.agent.tasks.records.refresh_list();
    let menu = app.agent_session_context_menu(&target);
    assert!(menu_has(&menu, TaskCommand::Integrate, true));
    assert!(menu_has(&menu, TaskCommand::Remove, true));
    app.run_agent_session_menu(
        MenuCommand::AgentTask(TaskCommand::Integrate),
        target.clone(),
    );
    let mut w = {
        let mut hub = app.link.shared.agents.borrow_mut();
        let integration = hub.integrations.pop().unwrap();
        let (id, cleanup) = (integration.id, integration.cleanup);
        assert!(!cleanup);
        hub.take_id(id).unwrap()
    };
    let id = w.id;
    let mut checks = Windows::default();
    checks.request(&mut [&mut w], id, false, None);
    let menu = worker_menu(&app, &w);
    assert!(menu_has(&menu, TaskCommand::Integrate, false));
    assert!(menu_has(&menu, TaskCommand::Remove, false));
    assert!(!menu_has(&menu, TaskCommand::Stop, true));
    let remove = MenuCommand::AgentSession(SessionCommand::Delete);
    app.run_agent_session_menu(remove, target.clone());
    app.run_agent_task_menu(MenuCommand::AgentTask(TaskCommand::Remove), id);
    assert!(s.saved_worker("first", 1).is_ok());
    assert!(app.link.shared.agents.borrow().removing.is_empty());
    checks.start(&mut w);
    checks.dispatch(&mut app);
    let mut checks = Windows::default();
    checks.advance(&mut w, false, false);
    checks.dispatch(&mut app);
    let mut checks = Windows::default();
    checks.open.push(dir.clone());
    checks.advance(&mut w, false, false);
    assert!(
        checks.notices[0]
            .1
            .contains(&t!("agent-task-written", count = 1))
    );
    assert!(checks.notices[0].1.contains(t!("agent-task-open")));
    assert_eq!(std::fs::read(s.dir.join("file")).unwrap(), b"manual");
    assert!(menu_has(&worker_menu(&app, &w), TaskCommand::Cleanup, true));
    app.agent.chat = s;
    assert_eq!(app.work_cards()[0].state, t!("agent-task-left"));
    assert_eq!(app.work_cards()[0].progress, Progress::Done);
    let restored = app.agent.chat.saved_worker("first", 1).unwrap();
    let worker = restored.links.worker.unwrap();
    assert!(worker.interrupted);
    assert_eq!(worker.state, Progress::Done);
    check_idle_errors(&app, &mut w);
    app.agent.tasks.records.refresh_list();
    app.link.shared.agents.borrow_mut().hold(w);
    assert!(menu_has(
        &app.agent_task_menu(id),
        TaskCommand::Delete,
        false
    ));
    app.run_agent_task_menu(MenuCommand::AgentTask(TaskCommand::Delete), id);
    assert!(app.link.shared.agents.borrow_mut().take_id(id).is_some());
    app.link
        .shared
        .agents
        .borrow_mut()
        .set_overview(Overview::default());
    assert!(
        app.agent_session_context_menu(&target)
            .iter()
            .any(|e| matches!(
                e,
                MenuEntry::Item(MenuCommand::AgentSession(SessionCommand::Delete), false)
            ))
    );
    app.run_agent_session_menu(remove, target);
    assert!(app.link.shared.agents.borrow().removed_links.is_empty());
    saved::forget_dir(&app.agent.chat.dir);
    let mut w = app.agent.chat.saved_worker("first", 1).unwrap();
    let root = w
        .links
        .worker
        .as_ref()
        .unwrap()
        .cleanup
        .as_ref()
        .unwrap()
        .remaining()
        .to_owned();
    assert_eq!(root, dir.parent().unwrap());
    std::fs::remove_dir_all(&root).unwrap();
    let mut checks = Windows::default();
    let id = w.id;
    checks.request(&mut [&mut w], id, true, None);
    checks.dispatch(&mut app);
    let mut checks = Windows::default();
    checks.advance(&mut w, false, false);
    assert_eq!(checks.notices[0].1, t!("agent-task-cleaned"));
    assert!(!dir.exists());
    worker_menu(&app, &w);
    assert_eq!(app.work_cards()[0].state, t!("agent-task-integrated"));
    check_idle_errors(&app, &mut w);
    assert!(!menu_has(
        &worker_menu(&app, &w),
        TaskCommand::Cleanup,
        true
    ));
    assert!(
        w.links
            .worker
            .as_ref()
            .unwrap()
            .status(false)
            .contains("Integrated")
    );
    app.agent.tasks.records.refresh_list();
    app.link.shared.agents.borrow_mut().hold(w);
    assert!(menu_has(
        &app.agent_task_menu(id),
        TaskCommand::Delete,
        true
    ));
    app.run_agent_task_menu(MenuCommand::AgentTask(TaskCommand::Delete), id);
    app.press_alert_for_test(t!("agent-session-menu-remove"));
    assert!(app.agent.chat.saved_worker("first", 1).is_err());
    saved::use_file_for_test(None);
}

fn check_idle_errors(app: &App, w: &mut Session) {
    for state in [Progress::Failed, Progress::Quota, Progress::Interrupted] {
        w.links.worker.as_mut().unwrap().state = state;
        worker_menu(app, w);
        assert_eq!(app.work_cards()[0].state, state.label());
    }
    w.links.worker.as_mut().unwrap().state = Progress::Done;
    worker_menu(app, w);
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

#[test]
fn restored_worker_title_and_reported_edits() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    ready_tree(&mut app, &mut h, &mut s);
    let mut w = s.saved_worker("first", 1).unwrap();
    let prompt = "You are carrying out a task given by another agent";
    w.apply(Event::History(vec![alula_agent::chat::Past::User(
        prompt.into(),
    )]));
    w.session = Some("thread1".into());
    assert_eq!(w.title().as_deref(), Some("Fix login"));
    w.begin_worker();
    w.links
        .worker
        .as_mut()
        .unwrap()
        .files
        .push("login.rs".into());
    finish(&mut w);
    let worker = w.links.worker.as_ref().unwrap();
    for text in [
        worker.status(false),
        w.links.reports.last().unwrap().2.clone(),
    ] {
        assert!(text.contains("reported by the edit tool: login.rs"));
        assert!(text.contains("Call integrate after reviewing the diff."));
    }
    saved::remember(&w, None);
    let mut data = saved::Saved::load();
    data.sessions
        .iter_mut()
        .find(|r| r.session == "thread1")
        .unwrap()
        .title = prompt.into();
    data.store();
    app.agent.tasks.records.refresh_list();
    assert!(
        app.agent
            .tasks
            .records
            .list
            .iter()
            .any(|r| r.session == "thread1" && r.title == "Fix login")
    );
    w.rename("custom");
    assert_eq!(w.title().as_deref(), Some("custom"));
    saved::use_file_for_test(None);
}

#[test]
fn workers_follow_waiting_and_pinned_leads_once() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    ready_tree(&mut app, &mut h, &mut s);
    saved::remember(&s, None);
    app.agent.tasks.records.refresh_list();
    let mut lead = s.row(None);
    let mut worker = h.parked[0].row(None);
    for (waiting, pinned, own_wait, own_pin) in [
        (true, false, false, false),
        (false, true, false, false),
        (true, false, true, false),
        (true, false, false, true),
        (false, true, true, false),
    ] {
        lead.state = if waiting {
            TaskState::Asking
        } else {
            TaskState::Idle
        };
        worker.state = if own_wait {
            TaskState::Asking
        } else {
            TaskState::Idle
        };
        for r in &mut app.agent.tasks.records.list {
            r.pinned = if r.session == "first" {
                pinned
            } else {
                own_pin
            };
        }
        app.link.shared.agents.borrow_mut().set_overview(Overview {
            sessions: vec![lead.clone(), worker.clone()],
            ..Default::default()
        });
        let lines = app.agent_session_lines();
        let rows: Vec<_> = lines
            .iter()
            .filter_map(|line| match line {
                Line::Live(l) if l.row.id == worker.id => Some(l),
                _ => None,
            })
            .collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].project.is_none(), rows[0].nested);
        assert!(
            lines
                .iter()
                .any(|l| matches!(l, Line::Live(r) if r.row.id == lead.id && r.project.is_some()))
        );
        assert_eq!(
            rows[0].nested,
            (!own_wait || waiting) && (!own_pin || pinned)
        );
        if waiting || own_wait {
            assert!(lines.iter().any(
                |l| matches!(l, Line::Asking(n) if *n == waiting as usize + own_wait as usize)
            ));
        }
        if pinned || own_pin {
            assert!(lines.iter().any(|l| matches!(l, Line::Pinned(1))));
        }
    }
    lead.state = TaskState::Asking;
    app.link.shared.agents.borrow_mut().set_overview(Overview {
        sessions: vec![lead],
        ..Default::default()
    });
    let record = app
        .agent
        .tasks
        .records
        .list
        .iter_mut()
        .find(|r| r.session == "thread1")
        .unwrap();
    record.worker.as_mut().unwrap().state = Progress::Failed;
    assert!(app.agent_session_lines().iter().any(|l| matches!(l,
        Line::Saved(r) if r.nested && r.detail_label() == Some(t!("agent-tasks-failed"))
    )));
    saved::use_file_for_test(None);
}

#[test]
fn user_conflict_and_card_states() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    std::fs::write(dir.join("file"), "ours").unwrap();
    std::fs::write(s.dir.join("file"), "theirs").unwrap();
    let mut w = h.parked.pop().unwrap();
    let id = w.id;
    app.agent.chat = s;
    let card = |app: &App, w: &Session| {
        worker_menu(app, w);
        app.work_cards().remove(0)
    };
    for state in [Progress::Failed, Progress::Quota, Progress::Interrupted] {
        w.links.worker.as_mut().unwrap().state = state;
        assert_eq!(card(&app, &w).state, state.label());
    }
    w.links.worker.as_mut().unwrap().state = Progress::Done;
    assert_eq!(card(&app, &w).state, t!("agent-task-to-integrate"));
    assert!(
        card(&app, &w)
            .counts
            .contains(&w.task.as_ref().unwrap().branch)
    );
    let mut checks = Windows::default();
    w.queue_for_test("pending");
    assert!(menu_has(
        &worker_menu(&app, &w),
        TaskCommand::Integrate,
        false
    ));
    checks.request(&mut [&mut w], id, false, None);
    assert_eq!(checks.notices[0].1, t!("agent-task-busy"));
    w.flow.drop_waiting();
    w.links.worker.as_mut().unwrap().state = Progress::Failed;
    checks.request(&mut [&mut w], id, false, None);
    assert_eq!(card(&app, &w).state, t!("agent-task-integrating"));
    assert_eq!(card(&app, &w).progress, Progress::Running);
    assert_eq!(w.row(None).state_label(), t!("agent-task-integrating"));
    checks.start(&mut w);
    checks.dispatch(&mut app);
    let mut checks = Windows::default();
    checks.advance(&mut w, true, false);
    checks.dispatch(&mut app);
    let mut checks = Windows::default();
    checks.advance(&mut w, true, false);
    assert_eq!(checks.notices[0].1, t!("agent-task-conflicts", count = 1));
    assert!(w.entries.last().unwrap().text.contains("file"));
    assert_eq!(card(&app, &w).state, t!("agent-task-conflict"));
    assert!(menu_has(
        &worker_menu(&app, &w),
        TaskCommand::Integrate,
        true
    ));
    assert_eq!(
        std::fs::read(app.agent.chat.dir.join("file")).unwrap(),
        b"theirs"
    );
    let mut frame = blank_app(false);
    frame.agent.chat.saved_loaded = true;
    frame.show_agent_chat_tab();
    frame.terminal.width = 480.;
    frame.relayout();
    std::mem::swap(&mut frame.agent.chat, &mut app.agent.chat);
    frame.agent.chat.saved_loaded = true;
    frame.agent.chat.push(EntryKind::Agent, "Review");
    worker_menu(&frame, &w);
    shoot_if_asked(&mut frame, "worker-conflict");
    for (status, state) in [
        ("failed", Progress::Failed),
        ("interrupted", Progress::Interrupted),
        ("quota", Progress::Quota),
    ] {
        w.begin_worker();
        if status == "quota" {
            w.apply(Event::RateLimit(RateLimit {
                window: "five_hour".into(),
                resets: None,
                used: Some(1.),
                rejected: true,
            }));
        }
        w.apply(Event::TurnDone {
            status: status.into(),
            error: None,
        });
        assert_eq!(card(&frame, &w).state, state.label());
        let worker = w.links.worker.as_ref().unwrap();
        for text in [
            worker.status(false),
            w.links.reports.last().unwrap().2.clone(),
        ] {
            assert!(text.contains("Do not integrate unless the user explicitly asks"));
            assert!(text.contains("none reported by the edit tool"));
        }
    }
    w.flow.deliver();
    w.queue_for_test("resolve");
    assert!(w.send_next(|_, _, _| true));
    finish(&mut w);
    let mut w = frame.agent.chat.saved_worker("first", 1).unwrap();
    assert_eq!(card(&frame, &w).state, t!("agent-task-to-integrate"));
    let id = w.id;
    let mut checks = Windows::default();
    checks.request(&mut [&mut w], id, false, None);
    checks.start(&mut w);
    checks.dispatch(&mut app);
    let mut checks = Windows::default();
    checks.advance(&mut w, true, false);
    assert!(!w.integrating());
    assert!(checks.notices[0].1.contains("file"));
    std::fs::write(dir.join("file"), "resolved").unwrap();
    std::fs::write(frame.agent.chat.dir.join("file"), "new conflict").unwrap();
    h.parked.push(w);
    call(&mut frame.agent.chat, "integrate");
    steps(&mut app, &mut h, &mut frame.agent.chat, 3);
    assert!(
        result(&mut frame.agent.chat)
            .unwrap()
            .contains("Conflict markers")
    );
    assert_eq!(card(&frame, &h.parked[0]).state, t!("agent-task-conflict"));
    let w = &mut h.parked[0];
    w.flow.restore_history = true;
    w.apply(Event::History(vec![alula_agent::chat::Past::User(
        "earlier".into(),
    )]));
    assert_eq!(w.entries[0].text, "earlier");
    assert!(w.entries.last().unwrap().text.contains("file"));
    saved::use_file_for_test(None);
}

#[test]
fn markerless_conflicts_are_reported_refused_and_saved() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    std::fs::write(dir.join("file"), b"\0worker").unwrap();
    std::fs::write(s.dir.join("file"), b"\0lead").unwrap();
    let checkout = std::fs::read(s.dir.join("file")).unwrap();
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 3);
    let reply = result(&mut s).unwrap();
    assert!(reply.contains("file") && reply.contains("one side") && reply.contains("git show "));
    assert!(!reply.contains("Conflict markers"));
    assert_eq!(std::fs::read(s.dir.join("file")).unwrap(), checkout);
    assert_eq!(std::fs::read(dir.join("file")).unwrap(), b"\0lead");
    call(&mut s, "integrate");
    run(&mut h, &mut s);
    assert!(result(&mut s).unwrap_err().contains("file"));
    assert!(h.parked[0].entries.last().unwrap().text.contains("file"));
    let restored = s.saved_worker("first", 1).unwrap();
    let worker = restored.links.worker.as_ref().unwrap();
    assert_eq!(
        worker.tree.as_ref().unwrap().markerless.as_deref(),
        Some([dir.join("file")].as_slice())
    );
    assert!(worker.tree.as_ref().unwrap().original.is_some());
    assert!(worker.status(false).contains("file") && worker.status(false).contains("git show"));

    saved::use_file_for_test(None);
}

#[test]
fn markerless_rework_needs_a_completed_round() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    std::fs::write(dir.join("file"), b"\0worker").unwrap();
    std::fs::write(s.dir.join("file"), b"\0lead").unwrap();
    let checkout = std::fs::read(s.dir.join("file")).unwrap();
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 3);
    result(&mut s).unwrap();
    call(&mut s, "follow_up");
    run(&mut h, &mut s);
    assert!(result(&mut s).unwrap().contains("accepted"));
    h.parked[0].flow.drop_waiting();
    h.parked[0].apply(Event::TurnDone {
        status: "failed".into(),
        error: None,
    });
    assert_eq!(
        h.parked[0].links.worker.as_ref().unwrap().state,
        Progress::Failed
    );
    assert!(
        !h.parked[0]
            .links
            .worker
            .as_ref()
            .unwrap()
            .tree
            .as_ref()
            .unwrap()
            .reworked
    );
    call(&mut s, "integrate");
    run(&mut h, &mut s);
    assert!(result(&mut s).unwrap_err().contains("file"));
    assert_eq!(std::fs::read(s.dir.join("file")).unwrap(), checkout);
    call(&mut s, "follow_up");
    run(&mut h, &mut s);
    assert!(result(&mut s).unwrap().contains("accepted"));
    assert!(!s.asking());
    std::fs::write(dir.join("file"), b"\0resolved").unwrap();
    finish(&mut h.parked[0]);
    assert!(
        h.parked[0]
            .links
            .worker
            .as_ref()
            .unwrap()
            .tree
            .as_ref()
            .unwrap()
            .reworked
    );
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 4);
    assert!(result(&mut s).unwrap().contains("Integrated"));
    assert_eq!(std::fs::read(s.dir.join("file")).unwrap(), b"\0resolved");
    assert!(!dir.exists());
    saved::use_file_for_test(None);
}

#[test]
fn modify_delete_conflict_is_markerless_and_refused() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    std::fs::remove_file(dir.join("file")).unwrap();
    std::fs::write(s.dir.join("file"), b"lead-modified").unwrap();
    let before = std::fs::read(s.dir.join("file")).unwrap();
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 3);
    let reply = result(&mut s).unwrap();
    assert!(
        reply.contains("file") && reply.contains("one side") && !reply.contains("Conflict markers")
    );
    assert_eq!(std::fs::read(s.dir.join("file")).unwrap(), before);
    call(&mut s, "integrate");
    run(&mut h, &mut s);
    assert!(result(&mut s).unwrap_err().contains("file"));
    saved::use_file_for_test(None);
}

#[test]
fn old_saved_markerless_field_refuses_all_conflicts_but_empty_does_not() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    let w = h.parked.last_mut().unwrap();
    let tree = w.links.worker.as_mut().unwrap().tree.as_mut().unwrap();
    tree.conflicts = vec![dir.join("file"), dir.join("other")];
    tree.markerless = None;
    saved::remember(w, None);
    let mut old = s.saved_worker("first", 1).unwrap();
    assert!(
        old.begin_integration(
            Some(&s.dir),
            &[],
            &[],
            Some(&Arc::new(OnceLock::new())),
            None
        )
        .is_err()
    );
    let parsed = place::Tree::parse(
        &old.links
            .worker
            .as_ref()
            .unwrap()
            .tree
            .as_ref()
            .unwrap()
            .json(),
    )
    .unwrap();
    assert!(parsed.markerless.is_none());
    let mut empty = old;
    empty
        .links
        .worker
        .as_mut()
        .unwrap()
        .tree
        .as_mut()
        .unwrap()
        .markerless = Some(Vec::new());
    assert!(
        empty
            .begin_integration(Some(&s.dir), &[], &[], None, None)
            .unwrap()
    );
    saved::use_file_for_test(None);
}

#[test]
fn hand_resolved_text_conflict_integrates_without_rework() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    std::fs::write(dir.join("file"), "worker").unwrap();
    std::fs::write(s.dir.join("file"), "lead").unwrap();
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 3);
    let reply = result(&mut s).unwrap();
    assert!(reply.contains("Conflict markers"));
    std::fs::write(dir.join("file"), "resolved").unwrap();
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 4);
    assert!(result(&mut s).unwrap().contains("Integrated"));
    assert_eq!(
        std::fs::read_to_string(s.dir.join("file")).unwrap(),
        "resolved"
    );
    saved::use_file_for_test(None);
}

#[test]
fn markerless_sidebar_confirmation_live_event_and_stale_consents() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    std::fs::write(dir.join("file"), b"\0worker").unwrap();
    std::fs::write(s.dir.join("file"), b"\0lead").unwrap();
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 3);
    let _ = result(&mut s).unwrap();
    let parked = h.parked.pop().unwrap();
    app.link.shared.agents.borrow_mut().hold(parked);
    let (id, consent) = {
        let agents = app.link.shared.agents.borrow();
        let w = agents.parked().next().unwrap();
        (
            w.id,
            w.links
                .worker
                .as_ref()
                .unwrap()
                .tree
                .as_ref()
                .unwrap()
                .consent()
                .unwrap(),
        )
    };
    app.handle_event(UserEvent::Agent(AgentEvent::MarkerlessIntegrate(
        AgentIntegrateTarget::Live(id),
        consent.clone(),
    )));
    let queued = app
        .link
        .shared
        .agents
        .borrow_mut()
        .integrations
        .pop()
        .unwrap();
    assert_eq!(queued.id, id);
    assert_eq!(queued.consent.as_ref(), Some(&consent));
    h.parked
        .push(app.link.shared.agents.borrow_mut().take_id(id).unwrap());
    std::fs::write(dir.join("file"), b"\0resolved").unwrap();
    let mut windows = Windows::default();
    let mut live = h.parked.iter_mut().collect::<Vec<_>>();
    windows.request(
        &mut live,
        queued.id,
        queued.cleanup,
        queued.consent.as_ref(),
    );
    steps(&mut app, &mut h, &mut s, 5);
    assert_eq!(std::fs::read(s.dir.join("file")).unwrap(), b"\0resolved");
    assert!(!dir.exists());

    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    std::fs::write(dir.join("file"), b"\0worker").unwrap();
    std::fs::write(s.dir.join("file"), b"\0lead").unwrap();
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 3);
    let _ = result(&mut s).unwrap();
    let w = h.parked.last_mut().unwrap();
    let consent = w
        .links
        .worker
        .as_ref()
        .unwrap()
        .tree
        .as_ref()
        .unwrap()
        .consent()
        .unwrap();
    assert!(
        w.begin_integration(Some(&s.dir), &[], &[], None, Some(&consent))
            .unwrap()
    );
    w.links.integration = None;
    let mut stale = consent.clone();
    stale.original = Some("0000000000000000000000000000000000000000".into());
    assert!(
        w.begin_integration(Some(&s.dir), &[], &[], None, Some(&stale))
            .is_err()
    );
    let files = w
        .links
        .worker
        .as_ref()
        .unwrap()
        .tree
        .as_ref()
        .unwrap()
        .decision_files()
        .to_vec();
    let mut changed = consent.clone();
    changed.files.push(dir.join("other"));
    assert!(
        w.begin_integration(Some(&s.dir), &[], &[], None, Some(&changed))
            .is_err()
    );
    let mut changed = consent.clone();
    changed.base = "0000000000000000000000000000000000000000".into();
    assert!(
        w.begin_integration(Some(&s.dir), &[], &[], None, Some(&changed))
            .is_err()
    );
    w.links.worker.as_mut().unwrap().running = true;
    assert!(
        w.begin_integration(Some(&s.dir), &[], &[], None, Some(&consent))
            .is_err()
    );
    w.links.worker.as_mut().unwrap().running = false;
    w.links.worker.as_mut().unwrap().integrated = true;
    assert!(
        w.begin_integration(Some(&s.dir), &[], &[], None, Some(&consent))
            .is_err()
    );
    assert_eq!(files.len(), 1);
    saved::use_file_for_test(None);
}

#[test]
fn markerless_status_choose_sentence_is_exactly_once() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    std::fs::write(dir.join("file"), b"\0worker").unwrap();
    std::fs::write(s.dir.join("file"), b"\0lead").unwrap();
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 3);
    let _ = result(&mut s);
    let status = h.parked[0].links.worker.as_ref().unwrap().status(false);
    assert_eq!(status.matches("Choose a version with").count(), 1);
    assert!(status.contains("git show \"") && status.contains("file"));
    h.parked[0]
        .links
        .worker
        .as_mut()
        .unwrap()
        .tree
        .as_mut()
        .unwrap()
        .original = None;
    let status = h.parked[0].links.worker.as_ref().unwrap().status(false);
    assert!(!status.contains("Choose a version with") && status.contains("file"));
    assert!(!status.contains("git show"));
    saved::use_file_for_test(None);
}

#[test]
fn markerless_saved_record_is_confirmed_once() {
    use super::super::records::SessionTarget;
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    std::fs::write(dir.join("file"), b"\0worker").unwrap();
    std::fs::write(s.dir.join("file"), b"\0lead").unwrap();
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 3);
    result(&mut s).unwrap();
    let consent = h.parked[0]
        .links
        .worker
        .as_ref()
        .unwrap()
        .tree
        .as_ref()
        .unwrap()
        .consent()
        .unwrap();
    drop(h);
    app.refresh_agent_records();
    let target = SessionTarget {
        backend: Backend::Codex,
        session: "thread1".into(),
    };
    let menu = app.agent_session_context_menu(&target);
    assert!(menu.iter().any(|e| matches!(
        e,
        MenuEntry::Item(MenuCommand::AgentTask(TaskCommand::Integrate), true)
    )));
    for confirm in [false, true] {
        app.run_agent_session_menu(
            MenuCommand::AgentTask(TaskCommand::Integrate),
            target.clone(),
        );
        assert!(app.link.shared.agents.borrow().parked().next().is_none());
        assert!(app.link.shared.agents.borrow().integrations.is_empty());
        answer_markerless(&mut app, confirm);
        assert_eq!(
            app.link.shared.agents.borrow().parked().count(),
            usize::from(confirm)
        );
    }
    {
        let hub = app.link.shared.agents.borrow();
        assert_eq!(hub.parked().count(), 1);
        assert_eq!(hub.integrations.len(), 1);
        assert_eq!(hub.integrations[0].consent.as_ref(), Some(&consent));
    }
    app.handle_event(UserEvent::Agent(AgentEvent::MarkerlessIntegrate(
        AgentIntegrateTarget::Saved(target.clone()),
        consent.clone(),
    )));
    {
        let hub = app.link.shared.agents.borrow();
        assert_eq!(hub.parked().count(), 1);
        assert_eq!(hub.integrations.len(), 1);
        assert_eq!(hub.integrations[0].consent.as_ref(), Some(&consent));
    }
    assert_eq!(app.notices.top().unwrap().text, t!("agent-task-busy"));
    let queued = app
        .link
        .shared
        .agents
        .borrow_mut()
        .integrations
        .pop()
        .unwrap();
    let id = app.link.shared.agents.borrow().parked().next().unwrap().id;
    let mut w = app.link.shared.agents.borrow_mut().take_id(id).unwrap();
    std::fs::write(dir.join("file"), b"\0resolved").unwrap();
    let mut windows = Windows::default();
    windows.request(
        &mut [&mut w],
        queued.id,
        queued.cleanup,
        queued.consent.as_ref(),
    );
    for _ in 0..6 {
        let mut windows = Windows::default();
        windows.start(&mut w);
        windows.dispatch(&mut app);
        let mut windows = Windows::default();
        windows.advance(&mut w, true, false);
        windows.dispatch(&mut app);
        if !w.integrating() {
            break;
        }
    }
    assert!(!w.integrating());
    assert_eq!(std::fs::read(s.dir.join("file")).unwrap(), b"\0resolved");
    assert!(!dir.exists());
    saved::use_file_for_test(None);
}

#[test]
fn menu_integrates_without_confirmation_when_nothing_is_undecided() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let _dir = ready_tree(&mut app, &mut h, &mut s);
    let w = h.parked.pop().unwrap();
    let id = w.id;
    app.link.shared.agents.borrow_mut().hold(w);
    let row = app
        .link
        .shared
        .agents
        .borrow()
        .parked()
        .next()
        .unwrap()
        .row(None);
    app.link.shared.agents.borrow_mut().set_overview(Overview {
        sessions: vec![row],
        ..Default::default()
    });
    app.run_agent_task_menu(MenuCommand::AgentTask(TaskCommand::Integrate), id);
    let hub = app.link.shared.agents.borrow();
    assert_eq!(hub.integrations.len(), 1);
    assert_eq!(hub.integrations[0].consent, None);
    drop(hub);

    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    std::fs::write(dir.join("file"), "worker").unwrap();
    std::fs::write(s.dir.join("file"), "lead").unwrap();
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 3);
    assert!(result(&mut s).unwrap().contains("Conflict markers"));
    let w = h.parked.pop().unwrap();
    let id = w.id;
    app.link.shared.agents.borrow_mut().hold(w);
    let parked_session = app.link.shared.agents.borrow_mut().take_id(id).unwrap();
    let _menu = worker_menu(&app, &parked_session);
    app.link.shared.agents.borrow_mut().hold(parked_session);
    app.run_agent_task_menu(MenuCommand::AgentTask(TaskCommand::Integrate), id);
    let hub = app.link.shared.agents.borrow();
    assert_eq!(hub.integrations.len(), 1);
    assert_eq!(hub.integrations[0].consent, None);
    saved::use_file_for_test(None);
}

/// 用键盘回答确认框。直接按回车是取消。
fn answer_markerless(app: &mut App, confirm: bool) {
    use winit::keyboard::{Key, NamedKey};
    let alert = app.overlays.alert.as_ref().unwrap();
    assert!(alert.detail.contains("file") && !alert.detail.contains("$files"));
    if confirm {
        app.alert_key(&Key::Named(NamedKey::ArrowRight), false);
    }
    app.alert_key(&Key::Named(NamedKey::Enter), false);
    assert!(app.overlays.alert.is_none());
}

#[test]
fn markerless_menu_asks_and_windows_requires_consent() {
    let (_tmp, mut app, mut s) = project();
    let mut h = AgentHub::default();
    let dir = ready_tree(&mut app, &mut h, &mut s);
    std::fs::write(dir.join("file"), b"\0worker").unwrap();
    std::fs::write(s.dir.join("file"), b"\0lead").unwrap();
    call(&mut s, "integrate");
    steps(&mut app, &mut h, &mut s, 3);
    result(&mut s).unwrap();
    let mut w = h.parked.pop().unwrap();
    let id = w.id;
    let queued = |app: &App| app.link.shared.agents.borrow().integrations.len();

    // 没有确认的请求不能绕过菜单。
    let mut windows = Windows::default();
    windows.request(&mut [&mut w], id, false, None);
    assert!(windows.notices[0].1.contains("file"));
    assert!(!w.integrating());

    let menu = MenuCommand::AgentTask(TaskCommand::Integrate);
    worker_menu(&app, &w);
    app.link.shared.agents.borrow_mut().hold(w);
    for open in [false, true] {
        // 停放的任务和本窗口正开着的任务都要询问。
        if open {
            app.agent.chat = app.link.shared.agents.borrow_mut().take_id(id).unwrap();
        }
        app.run_agent_task_menu(menu, id);
        assert_eq!(queued(&app), 0);
        // 已有提示框时不能再弹，要说明原因。
        app.run_agent_task_menu(menu, id);
        let notice = app.notices.top().unwrap();
        assert!(notice.text.contains("file") && !notice.text.contains("$files"));
        let notice = notice.id;
        app.notices.close(notice, None);
        answer_markerless(&mut app, false);
        assert_eq!(queued(&app), 0);

        app.run_agent_task_menu(menu, id);
        answer_markerless(&mut app, true);
        let request = app
            .link
            .shared
            .agents
            .borrow_mut()
            .integrations
            .pop()
            .unwrap();
        assert!(request.id == id && !request.cleanup && request.consent.is_some());
        assert_eq!(queued(&app), 0);
    }
    assert_eq!(std::fs::read(s.dir.join("file")).unwrap(), b"\0lead");
    saved::use_file_for_test(None);
}
