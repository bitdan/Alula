use super::super::{ChatHit, EntryKind, MenuKind};
use super::test_support::*;
use super::*;
use crate::app::App;
use crate::app::UserEvent;
use crate::app::agent::AgentEvent;
use crate::app::agent::chat::{Session, saved};
use crate::app::agent::hub::AgentHub;
use crate::app::agent::tasks::{Line, Overview, Step, TaskAction, TaskCommand, TaskState};
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::app::snapshot::{blank_app, paint, shoot_if_asked};
use alula_agent::chat::{ApprovalKind, Backend, Decision, Input};
use alula_agent::chat::{Event, RateLimit};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use winc_config::Json;
use winc_i18n::t;

#[test]
fn toggle_only_on_idle_claude() {
    let mut app = blank_app(false);
    assert!(!app.agent.chat.get().links.leads);
    app.agent.chat.get_mut().side = true;
    app.toggle_agent_leads();
    assert!(!app.agent.chat.get().links.leads);
    app.agent.chat.get_mut().side = false;
    app.agent.chat.get_mut().backend = Backend::Codex;
    app.toggle_agent_leads();
    assert!(!app.agent.chat.get().links.leads);
    app.agent.chat.get_mut().backend = Backend::Claude;
    app.agent.chat.get_mut().queue_for_test("draft");
    app.toggle_agent_leads();
    assert!(app.agent.chat.get().links.leads);
    app.agent.chat.get_mut().links.unfinished = true;
    app.toggle_agent_leads();
    assert!(app.agent.chat.get().links.leads);
    app.agent.chat.get_mut().links.unfinished = false;
    app.agent.chat.get_mut().flow.begin_turn();
    app.toggle_agent_leads();
    assert!(app.agent.chat.get().links.leads);
    assert!(!app.agent.chat.get().fresh().links.leads);
    assert_eq!(app.agent.chat.get().flow.waiting_for_test(), ["draft"]);
    app.agent.chat.get_mut().reset_conversation();
    assert!(!app.agent.chat.get().links.leads);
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
    *app.agent.chat.get_mut() = lead("one");
    app.agent.chat.get_mut().restore_links(r);
    let mut chat = app.agent.chat.get_mut();
    let flow = &mut chat.flow;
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
    drop(chat);
    app.press_agent_chat(super::super::ChatHit::RemoveNext);
    let mut chat = app.agent.chat.get_mut();
    let flow = &mut chat.flow;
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
    app.agent.chat.get_mut().backend = Backend::Codex;
    app.agent.chat.get_mut().session = Some("ordinary".into());
    saved::remember(&app.agent.chat.get(), None);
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
    *app.agent.chat.get_mut() = w;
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
fn delegation_frames() {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    app.agent.chat.get_mut().backend = Backend::Claude;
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
    *app.agent.chat.get_mut() = lead("one");
    app.agent.chat.get_mut().saved_loaded = true;
    app.agent.chat.get_mut().dir = app.agent_cwd();
    app.agent
        .chat
        .get_mut()
        .push(EntryKind::User, "修复登录超时");
    paint(&mut app);
    app.press_agent_chat(ChatHit::Lead);
    let item = app.agent.view.menu.as_ref().unwrap().items.first().unwrap();
    assert!(item.checked && !item.disabled);
    app.press_agent_chat(ChatHit::Pick(0));
    assert!(!app.agent.chat.get().links.leads);
    app.toggle_agent_leads();
    assert!(app.agent.chat.get().links.leads);
    app.agent.chat.get_mut().links.unfinished = true;
    let items = app.agent.chat.get().more_items();
    assert!(items.first().unwrap().disabled);
    assert_eq!(items.first().unwrap().detail, t!("agent-lead-busy"));
    app.agent.chat.get_mut().links.unfinished = false;
    let mut h = AgentHub::default();
    call(&mut app.agent.chat.get_mut(), "delegate");
    run(&mut h, &mut app.agent.chat.get_mut());
    let mut s = app.agent.chat.get_mut();
    if let ApprovalKind::Delegation { text, .. } = &mut s.approvals[0].what {
        *text = "检查登录请求的超时设置。\n补充测试，验证重试逻辑。\n".repeat(60);
    }
    drop(s);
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
    app.agent.chat.get_mut().approvals[0].id = Json::String("next".into());
    paint(&mut app);
    assert_eq!(app.agent.view.delegation.as_ref().unwrap().offset, 0.);
    let old = app.agent.chat.get().approvals[0].what.clone();
    if let ApprovalKind::Delegation { folder, .. } = &mut app.agent.chat.get_mut().approvals[0].what
    {
        *folder = "folder/".repeat(300);
    }
    paint(&mut app);
    assert!(app.agent_hit_rect(allow).is_none());
    assert!(
        app.agent_hit_rect(ChatHit::Approve(Decision::Deny))
            .is_some()
    );
    app.agent.chat.get_mut().approvals[0].what = old;
    app.agent.chat.get_mut().approvals[0].id = Json::String("call".into());
    app.agent.chat.get_mut().approve(Decision::Allow);
    run(&mut h, &mut app.agent.chat.get_mut());
    let mut w = h.parked.pop().unwrap();
    let id = w.id;
    w.apply(Event::Text("检查登录请求".into()));
    let mut overview = Overview {
        sessions: vec![app.agent.chat.get().row(None)],
        ..Default::default()
    };
    {
        let mut hub = app.link.shared.agents.borrow_mut();
        hub.parked.push(w);
        hub.set_overview(overview.clone());
    }
    // 指挥本身空闲，侧栏也没打开，只有任务卡片需要计时。
    assert!(!app.agent.chat.get().busy());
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
        matches!(lines.as_slice(),[Line::Schedules,Line::Section(_),Line::Project{count:2,..},Line::Live(_),Line::Live(w)] if w.nested)
    );
    app.open_agent_line(&lines[2]);
    let folded = app.agent_session_lines();
    let [
        Line::Schedules,
        Line::Section(_),
        Line::Project { count: 2, top, .. },
    ] = folded.as_slice()
    else {
        panic!("{folded:?}");
    };
    let state = top.as_ref().map(|(_, state)| *state);
    assert_eq!(state, Some(TaskState::Running), "收起时说正在做的执行者");
    app.open_agent_line(&folded[2]);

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
        [Line::Schedules, Line::Section(_), Line::Project { asking: 1, .. }, Line::Live(_), Line::Live(w), ..] if w.nested && w.row.id == id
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
    assert_eq!(app.agent.chat.get().id, id);
    assert_eq!(lead_badge(&app.agent.chat.get()), Some(ChatHit::BackToLead));
    saved::use_file_for_test(None);
}

#[test]
fn worker_cards_follow_the_same_task_across_rounds_and_removal() {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut app = blank_app(false);
    *app.agent.chat.get_mut() = lead("one");
    assert!(!app.delegation_dirty());
    app.git.status = Some(winc_editor::git::Status {
        entries: vec![winc_editor::git::Entry {
            path: app.agent.chat.get().dir.join("a"),
            from: None,
            staged: None,
            unstaged: Some(winc_editor::git::Change::Modified),
            is_dir: false,
            is_submodule: false,
        }],
        ..Default::default()
    });
    assert!(app.delegation_dirty());
    let mut h = AgentHub::default();
    start(&mut h, &mut app.agent.chat.get_mut());
    app.agent.chat.get_mut().push(EntryKind::Agent, "review");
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
    call(&mut app.agent.chat.get_mut(), "follow_up");
    run(&mut h, &mut app.agent.chat.get_mut());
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
    app.agent.chat.get_mut().entries.clear();
    app.agent
        .chat
        .get_mut()
        .apply(Event::History(vec![alula_agent::chat::Past::User(
            "重新载入".into(),
        )]));
    assert!(app.agent.chat.get().links.positions.is_empty());
    app.refresh_agent_records();
    assert_eq!(app.work_cards()[0].at, app.agent.chat.get().entries.len());
    saved::forget(Backend::Codex, "thread");
    app.refresh_agent_records();
    assert!(app.work_cards().is_empty());
    saved::use_file_for_test(None);
}

#[test]
fn finished_tasks_and_dirty_rework() {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    app.terminal.width = 480.;
    app.relayout();
    *app.agent.chat.get_mut() = lead("one");
    app.agent.chat.get_mut().saved_loaded = true;
    app.agent.chat.get_mut().dir = app.agent_cwd();
    app.agent
        .chat
        .get_mut()
        .push(EntryKind::User, "修复登录超时，再检查重试逻辑。");
    let mut h = AgentHub::default();
    start(&mut h, &mut app.agent.chat.get_mut());
    finish(&mut h.parked[0]);
    let w = h.parked[0].links.worker.as_mut().unwrap();
    w.title = "修复登录超时".into();
    w.files.push("login.rs".into());
    w.left = 0;
    call(&mut app.agent.chat.get_mut(), "delegate");
    run(&mut h, &mut app.agent.chat.get_mut());
    h.parked[1].end_worker("failed");
    h.parked[1].links.worker.as_mut().unwrap().title = "检查重试逻辑".into();
    let rows = h.parked.iter().map(|s| s.row(None)).collect();
    app.link.shared.agents.borrow_mut().set_overview(Overview {
        sessions: rows,
        ..Default::default()
    });
    assert!(app.work_cards()[1].counts.is_empty());
    assert!(!app.work_cards()[0].counts.contains('0'));
    app.agent.chat.get_mut().flow.drop_waiting();
    shoot_if_asked(&mut app, "worker-results");
    assert!(app.agent.elapsed_at.is_none());
    app.git.status = Some(winc_editor::git::Status {
        entries: vec![winc_editor::git::Entry {
            path: app.agent.chat.get().dir.join("login.rs"),
            from: None,
            staged: None,
            unstaged: Some(winc_editor::git::Change::Modified),
            is_dir: false,
            is_submodule: false,
        }],
        ..Default::default()
    });
    call(&mut app.agent.chat.get_mut(), "follow_up");
    run(&mut h, &mut app.agent.chat.get_mut());
    if let ApprovalKind::Delegation { text, .. } = &mut app.agent.chat.get_mut().approvals[0].what {
        *text = "请补上超时后的重试测试。\n保留现有的登录流程。".into();
    }
    shoot_if_asked(&mut app, "delegation-rework");
    assert!(
        app.agent_hit_rect(ChatHit::Approve(Decision::Allow))
            .is_some()
    );
    saved::use_file_for_test(None);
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
    app.start_delegated_tree(&mut w);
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
    *app.agent.chat.get_mut() = w;
    app.retry_agent_setup();
    assert!(app.agent.chat.get().worker_running());
    app.agent.chat.get_mut().poll_prep();
    assert_eq!(app.agent.chat.get().links.reports.len(), 2);
    app.skip_agent_setup();
    let w = app.agent.chat.get_mut();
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
        app.start_delegated_tree(w);
        assert!(w.active());
        match how {
            "restart" => {
                recover();
                recover();
                let restored = s.saved_worker("first", 1).unwrap();
                assert_eq!(restored.dir, w.dir);
                assert!(!restored.active());
                let mut restarted = AgentHub::default();
                let seat = restarted.seat(s.fresh());
                restarted.restore_unopened_trees(&seat);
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
    let (settings, shared) = (app.agent_settings(), app.link.shared.clone());
    (shared.agents.borrow_mut()).prepare_calls(&settings, &app);
    {
        let mut h = app.link.shared.agents.borrow_mut();
        let mut added = vec![];
        settle(&mut h.parked.iter_mut().collect(), &mut added, true, |_| {
            true
        });
        h.parked.extend(added);
    }
    (shared.agents.borrow_mut()).start_delegated_trees(&settings, None, &mut app);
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
    app.start_delegated_tree(w);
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
    app.start_delegated_tree(w);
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
    windows.dispatch(&app.agent_settings().tools, None);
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
        windows.dispatch(&app.agent_settings().tools, None);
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
    app.start_delegated_tree(w);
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
    checks.dispatch(&app.agent_settings().tools, None);
    let mut checks = Windows::default();
    checks.advance(&mut w, false, false);
    checks.dispatch(&app.agent_settings().tools, None);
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
    *app.agent.chat.get_mut() = s;
    assert_eq!(app.work_cards()[0].state, t!("agent-task-left"));
    assert_eq!(app.work_cards()[0].progress, Progress::Done);
    let restored = app.agent.chat.get().saved_worker("first", 1).unwrap();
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
    saved::forget_dir(&app.agent.chat.get().dir);
    let mut w = app.agent.chat.get().saved_worker("first", 1).unwrap();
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
    checks.dispatch(&app.agent_settings().tools, None);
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
    assert!(app.agent.chat.get().saved_worker("first", 1).is_err());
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
        // 别的项目默认收着，先展开。
        for line in app.agent_session_lines() {
            if matches!(line, Line::Project { open: false, .. }) {
                app.open_agent_line(&line);
            }
        }
        let lines = app.agent_session_lines();
        let rows: Vec<_> = lines
            .iter()
            .filter_map(|line| match line {
                Line::Live(l) if l.row.id == worker.id => Some(l),
                _ => None,
            })
            .collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].project.is_some(), own_pin && !pinned);
        assert!(lines.iter().any(
            |l| matches!(l, Line::Live(r) if r.row.id == lead.id && r.project.is_some() == pinned)
        ));
        assert_eq!(rows[0].nested, !own_pin || pinned);
        if waiting || own_wait {
            // 收藏的不再计入项目。
            let inside = [(waiting, pinned), (own_wait, own_pin || pinned)];
            let count = inside.iter().filter(|(on, out)| *on && !out).count();
            assert!(
                lines
                    .iter()
                    .any(|l| matches!(l, Line::Project { asking, .. } if *asking == count))
            );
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
    *app.agent.chat.get_mut() = s;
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
    checks.dispatch(&app.agent_settings().tools, None);
    let mut checks = Windows::default();
    checks.advance(&mut w, true, false);
    checks.dispatch(&app.agent_settings().tools, None);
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
        std::fs::read(app.agent.chat.get().dir.join("file")).unwrap(),
        b"theirs"
    );
    let mut frame = blank_app(false);
    frame.agent.chat.get_mut().saved_loaded = true;
    frame.show_agent_chat_tab();
    frame.terminal.width = 480.;
    frame.relayout();
    let here = app.agent.chat.replace(Session::default());
    app.agent.chat.replace(frame.agent.chat.replace(here));
    frame.agent.chat.get_mut().saved_loaded = true;
    frame.agent.chat.get_mut().push(EntryKind::Agent, "Review");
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
    let mut w = frame.agent.chat.get().saved_worker("first", 1).unwrap();
    assert_eq!(card(&frame, &w).state, t!("agent-task-to-integrate"));
    let id = w.id;
    let mut checks = Windows::default();
    checks.request(&mut [&mut w], id, false, None);
    checks.start(&mut w);
    checks.dispatch(&app.agent_settings().tools, None);
    let mut checks = Windows::default();
    checks.advance(&mut w, true, false);
    assert!(!w.integrating());
    assert!(checks.notices[0].1.contains("file"));
    std::fs::write(dir.join("file"), "resolved").unwrap();
    std::fs::write(frame.agent.chat.get().dir.join("file"), "new conflict").unwrap();
    h.parked.push(w);
    call(&mut frame.agent.chat.get_mut(), "integrate");
    steps(&mut app, &mut h, &mut frame.agent.chat.get_mut(), 3);
    assert!(
        result(&mut frame.agent.chat.get_mut())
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
    let parsed = alula_host::chat::lead::place::Tree::parse(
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
        windows.dispatch(&app.agent_settings().tools, None);
        let mut windows = Windows::default();
        windows.advance(&mut w, true, false);
        windows.dispatch(&app.agent_settings().tools, None);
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
            let taken = app.link.shared.agents.borrow_mut().take_id(id);
            app.agent.chat.replace(taken.unwrap());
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
