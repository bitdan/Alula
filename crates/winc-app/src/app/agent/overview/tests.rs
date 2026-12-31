//! 总览：四节什么时候出现、能不能就地答复、和侧栏、会话怎么来回切。

mod history;
use std::path::PathBuf;
use std::time::Instant;

use alula_agent::chat::{Backend, RateLimit};
use alula_remote::Brief;
use winit::event::MouseButton;

use super::*;
use crate::app::agent::chat::remote::Card;
use crate::app::agent::tasks::{TaskCard, TaskHit, WindowId, live_row};
use crate::app::snapshot::{blank_app, shoot_if_asked, shoot_sized};

fn asking(id: u64, text: &str, answerable: bool) -> TaskRow {
    let mut row = live_row(id, "F:/code/site", "装依赖", TaskState::Asking);
    row.card = Some(TaskCard {
        caption: winc_i18n::t!("agent-overview-ask-command"),
        text: text.to_owned(),
        request: answerable.then_some(Card {
            cards: 1,
            id: winc_config::Json::Null,
            step: 0,
        }),
    });
    row.touched = Some(super::super::chat::saved_now());
    row
}

fn staged(dark: bool, rows: Vec<TaskRow>) -> App {
    let mut app = blank_app(dark);
    app.agent.chat.get_mut().saved_loaded = true;
    app.link.shared.agents.borrow_mut().overview.sessions = rows;
    app.show_agent_tasks();
    app.open_overview();
    app
}

fn hits(app: &App) -> &[(Rect, OverviewHit)] {
    &app.agent.overview.as_ref().unwrap().hits
}

fn answers(app: &App, id: u64) -> usize {
    let on = |hit: &&(Rect, OverviewHit)| matches!(&hit.1, OverviewHit::Answer(r, _) if r.id == id);
    hits(app).iter().filter(on).count()
}

fn press(app: &mut App, find: impl Fn(&OverviewHit) -> bool) {
    let rect = (hits(app).iter()).find(|(_, hit)| find(hit)).unwrap().0;
    app.pointer.mouse = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
}

#[test]
fn it_lists_what_waits_runs_and_finished() {
    let now = super::super::chat::saved_now();
    let limit = |window: &str, used, left| RateLimit {
        window: window.into(),
        used: Some(used),
        resets: Some(now + left),
        rejected: false,
    };
    let limits = vec![
        limit("seven_day", 0.4, 400_000),
        limit("five_hour", 0.82, 3700),
    ];
    use super::super::{AgentEvent, quota};
    for (dark, name) in [(false, "overview"), (true, "overview-dark")] {
        let mut running = live_row(2, "F:/code/app", "重构登录", TaskState::Running);
        running.since = Some(Instant::now());
        running.brief = Some(Brief {
            text: "修测试".into(),
            step: Some((3, 4)),
        });
        let mut done = live_row(3, "F:/code/app", "更新 README", TaskState::Done);
        done.brief = Some(Brief {
            text: "改好了，加了安装的说明".into(),
            step: None,
        });
        let mut failed = live_row(4, "F:/code/app", "导出", TaskState::Failed);
        failed.brief = Some(Brief {
            text: "网络断了".into(),
            step: None,
        });
        let idle = live_row(5, "F:/code/app", "聊聊", TaskState::Idle);
        let rows = vec![asking(1, "npm install", true), running, done, failed, idle];
        let mut app = staged(dark, rows);
        let dir = tempfile::tempdir().unwrap();
        app.link.shared.agents.borrow_mut().schedule =
            alula_host::schedule::Schedule::for_test(dir.path().join("schedules")).unwrap();
        let started = Instant::now();
        app.agent.overview.as_mut().unwrap().reading_quota = Some(started);
        let before = quota::latest(Backend::Codex);
        app.agent_event(AgentEvent::CodexQuota(
            started,
            before,
            Some(limits.clone()),
        ));
        assert_eq!(quota::latest(Backend::Codex), limits);
        assert!(app.agent.overview.as_ref().unwrap().reading_quota.is_none());
        app.link.shared.agents.borrow_mut().overview.terminals = vec![TermRow {
            window: WindowId(7),
            tab: 1,
            dir: PathBuf::from("F:/code/app"),
            title: "claude".into(),
            state: TaskState::Running,
        }];
        shoot_sized(&mut app, (1280.0, 900.0), name);
        let open: Vec<u64> = (hits(&app).iter())
            .filter_map(|(_, hit)| match hit {
                OverviewHit::Open(row) => Some(row.id),
                _ => None,
            })
            .collect();
        // 等你处理的有「打开会话」按钮，标题也能点；空闲的不列。
        assert_eq!(open, [1, 1, 2, 3, 4], "{name}");
        assert_eq!(answers(&app, 1), 2);
        let terminal = |(_, hit): &(Rect, OverviewHit)| matches!(hit, OverviewHit::Terminal(_));
        assert!(hits(&app).iter().any(terminal));
        app.terminal.width = 360.;
        shoot_sized(&mut app, (1200.0, 900.0), &format!("{name}-small"));
        assert!(
            hits(&app)
                .iter()
                .any(|(_, hit)| *hit == OverviewHit::RefreshQuota)
        );
        let next = started + std::time::Duration::from_secs(1);
        app.agent.overview.as_mut().unwrap().reading_quota = Some(next);
        app.agent_event(AgentEvent::CodexQuota(started, limits.clone(), None));
        assert_eq!(
            app.agent.overview.as_ref().unwrap().reading_quota,
            Some(next)
        );
        app.agent_event(AgentEvent::CodexQuota(next, limits.clone(), None));
        assert!(app.agent.overview.as_ref().unwrap().quota_failed);
        assert_eq!(quota::latest(Backend::Codex), limits);
    }
}

#[test]
fn only_what_is_shown_whole_can_be_answered_here() {
    let long = (0..30).map(|i| format!("echo {i}\n")).collect::<String>();
    let rows = vec![
        asking(1, "npm install", true),
        asking(2, &long, true),
        asking(3, "用哪个数据库？", false),
    ];
    let mut app = staged(false, rows);
    shoot_sized(&mut app, (1280.0, 1400.0), "overview-asking");
    assert_eq!(answers(&app, 1), 2);
    assert_eq!(answers(&app, 2), 0, "没有全露出来的要打开会话再答");
    assert_eq!(answers(&app, 3), 0, "问题要打开会话再答");
    press(&mut app, |hit| {
        matches!(hit, OverviewHit::Answer(_, Decision::Allow))
    });
    let actions = app.link.shared.agents.borrow_mut().take_actions();
    let [
        super::super::tasks::TaskAction::Answer {
            id: 1, decision, ..
        },
    ] = actions.as_slice()
    else {
        panic!("{actions:?}");
    };
    assert_eq!(*decision, Decision::Allow);
}

#[test]
fn the_sidebar_opens_and_closes_it_and_the_session_stays() {
    let mut app = staged(false, Vec::new());
    app.close_overview();
    app.show_agent_chat_tab();
    shoot_if_asked(&mut app, "overview-before");
    let id = app.agent.chat.get().id;
    assert!(app.agent_chat_shown());
    let entry = |app: &App| {
        let found = (app.agent.tasks.hits.iter()).find(|(_, hit)| *hit == TaskHit::Overview);
        let rect = found.unwrap().0;
        (rect.x + 5.0, rect.y + 5.0)
    };
    let (x, y) = entry(&app);
    assert!(app.click_agent_tasks(x, y));
    shoot_if_asked(&mut app, "overview-empty");
    assert!(app.agent_panel_shown() && !app.agent_chat_shown());
    let open = |app: &App| {
        hits(app)
            .iter()
            .map(|(_, hit)| hit.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        open(&app),
        [OverviewHit::RefreshQuota, OverviewHit::Close],
        "空总览也能刷新额度"
    );
    // 盖着的会话收不到点击。
    let area = app.agent.view.area;
    assert!(
        app.agent_chat_hit(area.right() - 20.0, area.bottom() - 40.0)
            .is_none()
    );
    app.settle_focus();
    assert_eq!(
        app.focus,
        crate::app::Focus::Agent(super::super::AgentFocus::Overview)
    );
    assert!(app.click_agent_tasks(x, y));
    assert!(app.agent_chat_shown());
    app.open_overview();
    shoot_if_asked(&mut app, "overview-again");
    press(&mut app, |hit| *hit == OverviewHit::Close);
    assert!(app.agent_chat_shown());
    assert_eq!(app.agent.chat.get().id, id);
    assert_eq!(
        app.focus,
        crate::app::Focus::Agent(super::super::AgentFocus::Input)
    );
}

#[test]
fn schedule_filtered_batch() {
    use manage::Command;
    use schedule::{Action, Field, View};
    let dir = tempfile::tempdir().unwrap();
    let mut app = staged(false, vec![]);
    let mut schedule =
        alula_host::schedule::Schedule::for_test(dir.path().join("schedules")).unwrap();
    let now = schedule.now().unwrap();
    for (project, name, prompt) in [
        ("Alpha", "Weekly summary", "汇总"),
        ("Alpha", "检查", "Weekly notes"),
        ("Alpha", "其他", "检查"),
        ("Beta", "Weekly summary", "汇总"),
    ] {
        schedule
            .save(
                None,
                alula_host::schedule::Plan {
                    name: name.into(),
                    prompt: prompt.into(),
                    project: dir.path().join(project),
                    backend: Backend::Claude,
                    mode: "default".into(),
                    model: None,
                    effort: None,
                    repeat: alula_host::schedule::Repeat::Daily,
                    time: 540,
                },
                now,
            )
            .unwrap();
    }
    app.link.shared.agents.borrow_mut().schedule = schedule;
    shoot_sized(&mut app, (1280., 900.), "overview-tasks");
    assert!(
        !hits(&app)
            .iter()
            .any(|(_, hit)| matches!(hit, OverviewHit::Schedule(_)))
    );
    app.open_agent_line(&crate::app::agent::tasks::Line::Schedules);
    assert_eq!(app.agent.overview.as_ref().unwrap().schedules, View::Manage);
    let click = |app: &mut App, cmd: Command, name: &str| {
        shoot_sized(app, (1280., 900.), name);
        press(
            app,
            |h| matches!(h, OverviewHit::Schedule(Action::List(c)) if c == &cmd),
        );
    };
    app.schedule_input(Field::Search, " bETa ".into());
    click(&mut app, Command::All, "batch-project-search");
    let selected = |app: &App| {
        app.agent
            .overview
            .as_ref()
            .unwrap()
            .manager
            .selected
            .iter()
            .copied()
            .collect::<Vec<_>>()
    };
    assert_eq!(selected(&app), [4]);
    app.schedule_input(Field::Search, "weekly".into());
    assert!(selected(&app).is_empty());
    click(&mut app, Command::Projects, "batch-search");
    click(
        &mut app,
        Command::Project(Some(dir.path().join("Alpha"))),
        "batch-projects",
    );
    click(&mut app, Command::Toggle(1), "batch-filtered");
    assert_eq!(selected(&app), [1]);
    click(&mut app, Command::All, "batch-one");
    assert_eq!(selected(&app), [1, 2]);
    click(&mut app, Command::All, "batch-all");
    assert!(selected(&app).is_empty());
    click(&mut app, Command::All, "batch-reset");
    click(&mut app, Command::Apply, "batch-archive");
    let check = |app: &App, archived| {
        for t in app.link.shared.agents.borrow().schedule.tasks() {
            assert_eq!(t.archived, archived && t.id <= 2);
        }
    };
    check(&app, true);
    click(&mut app, Command::Scope(true), "batch-empty");
    click(&mut app, Command::All, "batch-archived");
    click(&mut app, Command::Apply, "batch-restore");
    check(&app, false);
    click(&mut app, Command::Clear, "batch-clear");
    let m = &app.agent.overview.as_ref().unwrap().manager;
    assert!(m.query.is_empty() && m.project.is_none() && m.selected.is_empty());
}

#[test]
fn schedule_editor_round_trip() {
    use schedule::{Action, Field};
    let dir = tempfile::tempdir().unwrap();
    let mut app = staged(false, vec![]);
    app.agent.chat.get_mut().dir = dir.path().to_owned();
    app.link.shared.agents.borrow_mut().schedule =
        alula_host::schedule::Schedule::for_test(dir.path().join("schedules")).unwrap();
    let click = |app: &mut App, action: Action, name: &str| {
        shoot_sized(app, (1280., 900.), name);
        press(
            app,
            |h| matches!(h, OverviewHit::Schedule(a) if a == &action),
        );
    };
    app.open_agent_line(&crate::app::agent::tasks::Line::Schedules);
    click(&mut app, Action::New, "schedule-empty");
    app.schedule_input(Field::Prompt, "检查项目最近的改动".into());
    let editor = app
        .agent
        .overview
        .as_mut()
        .unwrap()
        .editor
        .as_mut()
        .unwrap();
    editor.models = vec![alula_agent::chat::ModelInfo {
        id: "test".into(),
        name: "Test".into(),
        description: String::new(),
        efforts: vec!["medium".into(), "high".into()],
        default_effort: Some("medium".into()),
        is_default: true,
    }];
    click(&mut app, Action::Model, "schedule-model");
    click(&mut app, Action::Effort, "schedule-effort");
    click(&mut app, Action::Save, "schedule-create");
    {
        let hub = app.link.shared.agents.borrow();
        let plan = &hub.schedule.tasks()[0].plan;
        assert_eq!(plan.model.as_deref(), Some("test"));
        assert_eq!(plan.effort.as_deref(), Some("medium"));
    }
    use crate::app::agent::tasks::Line;
    let lines = app.agent_session_lines();
    let task = lines
        .iter()
        .find(|l| matches!(l, Line::Schedule { id: 1, .. }))
        .unwrap();
    app.open_agent_line(task);
    click(&mut app, Action::History(1, 10), "schedule-detail");
    click(&mut app, Action::Task(1), "schedule-history");
    click(&mut app, Action::Archive(1, true), "schedule-archive");
    assert!(app.link.shared.agents.borrow().schedule.pending());
    let lines = app.agent_session_lines();
    assert!(
        !lines
            .iter()
            .any(|l| matches!(l, Line::Schedule { .. } | Line::Archived(..)))
    );
    app.open_agent_line(lines.iter().find(|l| matches!(l, Line::Schedules)).unwrap());
    click(&mut app, Action::Zones, "schedule-zones");
    app.schedule_input(Field::Zone, "tokyo".into());
    click(
        &mut app,
        Action::SetZone("Asia/Tokyo".into()),
        "schedule-filter",
    );
    assert!(
        app.link
            .shared
            .agents
            .borrow()
            .schedule
            .zone_label()
            .ends_with("UTC+09:00")
    );
    use manage::Command;
    click(
        &mut app,
        Action::List(Command::Scope(true)),
        "schedule-unarchived",
    );
    click(&mut app, Action::Archive(1, false), "schedule-archived");
    click(
        &mut app,
        Action::List(Command::Scope(false)),
        "schedule-restored",
    );
    assert!(
        app.agent_session_lines()
            .iter()
            .any(|l| matches!(l, Line::Schedule { id: 1, .. }))
    );
    click(&mut app, Action::Pause(1, true), "schedule-list");
    assert!(!app.link.shared.agents.borrow().schedule.pending());
    click(&mut app, Action::Edit(1), "schedule-paused");
    app.schedule_input(Field::Name, "每日检查".into());
    click(&mut app, Action::Save, "schedule-edit");
    assert_eq!(
        app.link.shared.agents.borrow().schedule.tasks()[0]
            .plan
            .name,
        "每日检查"
    );
    click(&mut app, Action::Edit(1), "schedule-renamed");
    click(&mut app, Action::Delete(1), "schedule-delete");
    assert_eq!(app.link.shared.agents.borrow().schedule.tasks().len(), 1);
    click(&mut app, Action::Delete(1), "schedule-confirm");
    assert!(app.link.shared.agents.borrow().schedule.tasks().is_empty());
}
