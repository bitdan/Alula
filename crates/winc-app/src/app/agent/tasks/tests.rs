//! 总览：状态怎么算、各窗口和停放着的会话汇总到一处、在一个窗口里答复另一个目录的审批。

use alula_agent::chat::{Approval, ApprovalKind, Event, Remember};

use super::*;
use crate::app::agent::hub::tests::opened;
use crate::app::agent::{AgentFocus, AgentHover};
use crate::app::{App, Focus, Hover};
use crate::winc::Winc;
use std::path::Path;

fn command_approval() -> Event {
    Event::Approval(Approval {
        id: winc_config::Json::Number(1.0),
        what: ApprovalKind::Command {
            command: "npm install".into(),
            reason: None,
        },
        remember: Remember::No,
        decisions: vec![Decision::Allow, Decision::Deny],
    })
}

fn done(error: Option<&str>) -> Event {
    Event::TurnDone {
        status: "completed".into(),
        error: error.map(str::to_owned),
    }
}

#[test]
fn the_state_follows_the_session_and_news_is_told_once() {
    let mut session = Session::default();
    assert_eq!(session.task_state(), TaskState::Idle);
    session.apply(Event::TurnStarted);
    assert_eq!(session.task_state(), TaskState::Running);
    let before = session.task_state();
    session.apply(command_approval());
    assert_eq!(session.task_state(), TaskState::Asking);
    assert!(matches!(
        session.news_since(before),
        Some((NoticeKind::Warning, _))
    ));
    assert_eq!(session.news_since(TaskState::Asking), None, "没变不再说");
    session.approvals.clear();
    session.apply(done(None));
    assert_eq!(session.task_state(), TaskState::Done);
    session.apply(Event::TurnStarted);
    session.apply(done(Some("503")));
    assert_eq!(session.task_state(), TaskState::Failed);
    assert!(matches!(
        session.news_since(TaskState::Running),
        Some((NoticeKind::Error, _))
    ));
    // 打断的不算出错。
    session.apply(Event::TurnStarted);
    session.apply(Event::TurnDone {
        status: "interrupted".into(),
        error: None,
    });
    assert_eq!(session.task_state(), TaskState::Idle);
}

#[test]
fn news_names_the_session_like_the_list_does() {
    let mut session = Session::default();
    session.dir = PathBuf::from("F:/work/fix-login-alt2");
    let agent = session.backend.name();
    // 等你处理、出错、答完三种都用同一个名字。
    let news = |s: &mut Session| {
        s.apply(Event::TurnStarted);
        s.apply(command_approval());
        let asks = s.news_since(TaskState::Running).unwrap().1;
        s.approvals.clear();
        s.apply(done(Some("503")));
        let failed = s.news_since(TaskState::Running).unwrap().1;
        s.apply(Event::TurnStarted);
        s.apply(done(None));
        let finished = s.news_since(TaskState::Running).unwrap().1;
        [asks, failed, finished]
    };
    let named = |name: &str| {
        [
            t!("agent-chat-parked-asks", agent = agent, name = name),
            t!("agent-chat-parked-failed", agent = agent, name = name),
            t!("agent-chat-parked-done", agent = agent, name = name),
        ]
    };
    assert_eq!(news(&mut session), named("fix-login-alt2"), "没有标题");
    session.push_for_test(EntryKind::User, "修复 登录\n还有别的");
    assert_eq!(news(&mut session), named("修复 登录"));
    session.rename("登录任务");
    assert_eq!(news(&mut session), named("登录任务"), "用户改的名字优先");
    session.name = Some(format!("第一行\n  {}", "长".repeat(60)));
    let short = format!("第一行 {}…", "长".repeat(35));
    assert_eq!(short.chars().count(), NEWS_NAME_LIMIT);
    assert_eq!(news(&mut session), named(&short));
}

#[test]
fn a_session_with_only_startup_notes_is_not_listed() {
    let mut session = Session::default();
    assert!(session.task_row(None).is_none());
    session.apply(Event::Hint("MCP 服务启动失败".into()));
    session.push_for_test(EntryKind::Error, "启动失败");
    assert!(session.task_row(None).is_none());
    // 建工作树失败后停放着：问题还在草稿里，要找得到。
    session.draft = Some(Default::default());
    assert!(session.task_row(None).is_some());
    session.draft = None;
    session.push_for_test(EntryKind::User, "问");
    assert!(session.task_row(None).is_some());
}

#[test]
fn a_session_is_seen_only_in_a_focused_window_with_the_chat_shown() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path());
    app.sync_agent_folder();
    app.agent.chat.apply(Event::TurnStarted);
    app.agent.chat.apply(done(None));
    app.window.focused = true;
    app.mark_agent_seen();
    assert_eq!(app.agent.chat.task_state(), TaskState::Done, "标签没开");
    app.show_agent_chat_tab();
    app.window.focused = false;
    app.mark_agent_seen();
    assert_eq!(app.agent.chat.task_state(), TaskState::Done, "窗口不在前台");
    app.window.focused = true;
    app.mark_agent_seen();
    assert_eq!(app.agent.chat.task_state(), TaskState::Idle);
}

#[test]
fn one_window_answers_an_approval_of_another_folder() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(opened(one.path()));
    let b = winc.add_detached(opened(two.path()));
    winc.app(a).sync_agent_folder();
    winc.app(b).sync_agent_folder();
    let app = winc.app(a);
    app.agent.chat.push_for_test(EntryKind::User, "装依赖");
    app.agent.chat.apply(Event::TurnStarted);
    app.agent.chat.apply(command_approval());
    let id = app.agent.chat.id;
    winc.settle_for_test();

    // B 里看到 A 的会话等着答复，卡片上能直接答。
    let row = {
        let app = winc.app(b);
        assert_eq!(app.agent_tasks_asking(), 1);
        let hub = app.link.shared.agents.borrow();
        hub.overview().sessions[0].clone()
    };
    assert_eq!(
        (row.id, row.state, row.window),
        (id, TaskState::Asking, Some(a.into()))
    );
    assert_eq!(row.title, "装依赖");
    let card = row.card.clone().unwrap();
    assert!(card.text.contains("npm install"), "{}", card.text);

    // 卡片画出来以后审批换了一个：不答到新的那个上。
    winc.app(a).agent.chat.cards += 1;
    winc.app(b).answer_agent_task(&row, Decision::Allow);
    winc.settle_for_test();
    assert_eq!(winc.app(a).agent.chat.approvals.len(), 1);
    winc.app(a).agent.chat.cards -= 1;

    winc.app(b).answer_agent_task(&row, Decision::Allow);
    winc.settle_for_test();
    assert!(winc.app(a).agent.chat.approvals.is_empty());
    let hub = |winc: &mut Winc| winc.app(b).link.shared.agents.borrow().overview().clone();
    assert_eq!(hub(&mut winc).sessions[0].state, TaskState::Running);

    // A 关掉以后会话停放着，照样能在 B 里答复。
    winc.app(a).agent.chat.apply(command_approval());
    winc.app(a).request_close_window();
    winc.settle_for_test();
    let row = hub(&mut winc).sessions[0].clone();
    assert_eq!((row.window, row.state), (None, TaskState::Asking));
    winc.app(b).answer_agent_task(&row, Decision::Deny);
    winc.settle_for_test();
    assert_eq!(hub(&mut winc).sessions[0].state, TaskState::Running);
}

#[test]
fn opening_a_parked_session_brings_that_one_back_in_the_window_of_its_folder() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(opened(one.path()));
    let b = winc.add_detached(opened(two.path()));
    winc.app(a).sync_agent_folder();
    // A 里两段会话，都停放起来；要的是先停放的那段。
    winc.app(a)
        .agent
        .chat
        .push_for_test(EntryKind::User, "第一段");
    let first = winc.app(a).agent.chat.id;
    winc.app(a).new_agent_session_for_test();
    winc.app(a)
        .agent
        .chat
        .push_for_test(EntryKind::User, "第二段");
    winc.app(a).request_close_window();
    winc.settle_for_test();
    let row = {
        let app = winc.app(b);
        let hub = app.link.shared.agents.borrow();
        (hub.overview().sessions.iter())
            .find(|r| r.id == first)
            .cloned()
            .unwrap()
    };

    // 没有开着那个目录的窗口：先等着，窗口打开那个目录后显示它。
    winc.app(b).open_agent_task(&row);
    winc.settle_for_test();
    winc.app(b).open_folder_now(one.path());
    winc.app(b).sync_agent_folder();
    winc.settle_for_test();
    assert_eq!(winc.app(b).agent.chat.id, first);
}

impl App {
    fn new_agent_session_for_test(&mut self) {
        let mut next = self.agent.chat.fresh();
        next.dir = self.agent_cwd();
        self.show_agent_session(next);
    }
}

/// 一段开着的会话。
fn live_row(id: u64, dir: &str, title: &str, state: TaskState) -> TaskRow {
    TaskRow {
        integration_idle: true,
        integrating: false,
        worker: None,
        id,
        window: None,
        dir: PathBuf::from(dir),
        title: title.into(),
        branch: None,
        base: None,
        repo: None,
        backend: Backend::Claude,
        session: None,
        settings: Default::default(),
        access: None,
        carrying: false,
        state,
        since: None,
        touched: None,
        card: None,
    }
}

#[test]
fn removal_warns_before_releasing_current_or_locked_worktree() {
    let tmp = tempfile::tempdir().unwrap();
    let tree = |name| winc_editor::git::Worktree {
        path: tmp.path().join(name),
        head: None,
        oid: None,
        locked: false,
        prunable: false,
    };
    for (current, index, locked) in [(1, 1, false), (0, 1, true), (1, 0, false)] {
        let mut app = crate::app::snapshot::blank_app(false);
        app.git.worktrees = vec![tree("main"), tree("task")];
        app.git.root = Some(app.git.worktrees[current].path.clone());
        app.git.worktrees[index].locked = locked;
        let mut row = live_row(42, "", "task", TaskState::Failed);
        row.dir = app.git.worktrees[index].path.clone();
        app.remove_agent_task(&row);
        let message = if locked {
            t!("agent-task-remove-locked")
        } else {
            t!("agent-task-remove-main")
        };
        assert_eq!(app.notices.text(), Some(message));
        let mut hub = app.link.shared.agents.borrow_mut();
        assert!(hub.removing.is_empty());
        assert!(hub.take_actions().is_empty());
    }
}

#[test]
fn sessions_are_grouped_by_project_with_the_waiting_ones_on_top() {
    use crate::app::snapshot::{blank_app, shoot_if_asked};
    let mut app = blank_app(false);
    app.agent.chat.saved_loaded = true;
    app.show_agent_chat_tab();
    let here = app.agent_cwd().to_string_lossy().into_owned();
    let mut worktree = live_row(94, "F:/trees/login", "重构登录", TaskState::Idle);
    worktree.repo = Some(app.agent_cwd());
    worktree.branch = Some("agent/login".into());
    let mut asking = live_row(95, "F:/code/site", "装依赖", TaskState::Asking);
    asking.card = Some(TaskCard {
        text: "npm install".into(),
        request: crate::app::agent::chat::remote::Card {
            cards: 1,
            id: winc_config::Json::Null,
            step: 0,
        },
    });
    let rows = [
        asking,
        live_row(91, &here, "修复登录超时", TaskState::Running),
        live_row(92, &here, "看看上游更新", TaskState::Idle),
        worktree,
        live_row(93, "F:/code/site", "统计热门项目", TaskState::Idle),
        live_row(96, "F:/code/site", "导出测试", TaskState::Done),
    ];
    app.link.shared.agents.borrow_mut().overview.sessions = rows.to_vec();
    app.show_agent_tasks();
    app.relayout();
    let ids = |app: &App| -> Vec<u64> {
        (app.agent.tasks.hits.iter())
            .filter_map(|(_, hit)| match hit {
                TaskHit::Line(Line::Live(live)) => Some(live.row.id),
                _ => None,
            })
            .collect()
    };
    let site = |app: &App| {
        (app.agent.tasks.hits.iter())
            .find(|(_, h)| matches!(h, TaskHit::Line(Line::Project { name, .. }) if name == "site"))
            .unwrap()
            .0
    };
    shoot_if_asked(&mut app, "agent-sessions");
    assert!(app.agent_tasks_shown());
    // 等你处理的在最上面；工作树任务在它的仓库下面；别的项目收着，只留答完没看的。
    assert_eq!(ids(&app), [95, 91, 92, 94, 96]);
    let away: Vec<bool> = (app.agent_session_lines().iter())
        .filter(|l| l.is_session())
        .map(|l| l.elsewhere().is_some())
        .collect();
    assert_eq!(away, [true, false, false, true, true]);
    let rect = site(&app);
    assert!(app.click_agent_tasks(rect.x + 5.0, rect.y + 5.0));
    shoot_if_asked(&mut app, "agent-sessions-open");
    assert_eq!(ids(&app), [95, 91, 92, 94, 93, 96]);

    // 会在别的窗口打开的行有提示，说得出是哪个项目。
    let rect = (app.agent.tasks.hits.iter())
        .find(|(_, h)| matches!(h, TaskHit::Line(Line::Live(l)) if l.row.id == 93))
        .unwrap()
        .0;
    let hover = app.hover_at(rect.x + 20.0, rect.y + 20.0);
    let Hover::Agent(AgentHover::Elsewhere(index)) = hover else {
        panic!("{hover:?}");
    };
    assert!(hover.has_tooltip());
    assert!(app.agent_elsewhere_tip(index).unwrap().1.contains("site"));
}

#[test]
fn the_keyboard_searches_and_walks_through_a_long_list() {
    use crate::app::agent::chat::use_file_for_test;
    use crate::app::snapshot::{blank_app, shoot_if_asked};
    use winit::keyboard::{Key, NamedKey};
    let state = tempfile::tempdir().unwrap();
    use_file_for_test(Some(state.path().join("agent-chat.json")));
    let mut app = blank_app(false);
    app.agent.chat.saved_loaded = true;
    for i in 0..40 {
        let mut session = Session::default();
        session.backend = Backend::ALL[i % 3];
        session.dir = app.agent_cwd();
        session.session = Some(i.to_string());
        session.push_for_test(EntryKind::User, &format!("第 {i} 段会话"));
        crate::app::agent::chat::remember(&session, None);
    }
    // 顶栏的钟：侧栏收着时也打开列表，焦点在搜索框里。
    app.set_sidebar(false);
    app.find_agent_sessions();
    app.settle_focus();
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Sessions));
    app.relayout();
    shoot_if_asked(&mut app, "agent-sessions-recent");
    let saved = |app: &App| {
        let lines = app.agent_session_lines();
        lines.iter().filter(|l| l.is_session()).count()
    };
    assert_eq!(saved(&app), 40);

    let key = |app: &mut App, key| assert!(app.session_search_key(&Key::Named(key)));
    key(&mut app, NamedKey::ArrowUp);
    shoot_if_asked(&mut app, "agent-sessions-end");
    assert!(app.agent.tasks.scroll > 0.0, "滚到键盘所在的一行");
    let cursor = app.agent.tasks.cursor.clone();
    let drawn = (app.agent.tasks.hits.iter())
        .any(|(_, h)| matches!(h, TaskHit::Line(l) if l.key() == cursor));
    assert!(drawn);

    app.edit_field(|f| {
        f.set_text("段会话 3");
        true
    });
    shoot_if_asked(&mut app, "agent-sessions-search");
    assert_eq!(app.agent.tasks.scroll, 0.0);
    key(&mut app, NamedKey::Enter);
    let first = app.agent.chat.record_id().map(str::to_owned);
    assert_eq!(first.as_deref(), Some("39"), "回车打开找到的第一段");

    // `Esc` 先清空，再离开。
    app.set_focus(Focus::Agent(AgentFocus::Sessions));
    key(&mut app, NamedKey::Escape);
    assert!(app.agent.tasks.search.text().is_empty());
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Sessions));
    key(&mut app, NamedKey::Escape);
    assert_eq!(app.focus, Focus::Editor);
    use_file_for_test(None);
}

#[test]
fn subfolders_and_worktrees_join_the_project_of_their_repository() {
    use crate::app::agent::tasks::list::folder_key;
    use crate::app::snapshot::blank_app;
    let mut app = blank_app(false);
    app.agent.chat.saved_loaded = true;
    let cwd = app.agent_cwd();
    let folders = [
        "F:/code/site",
        "F:/code/site/web",
        "F:/trees/fix",
        "F:/notes",
    ];
    app.link.shared.agents.borrow_mut().overview.sessions = (folders.iter().zip(1..))
        .map(|(dir, id)| live_row(id, dir, dir, TaskState::Idle))
        .collect();
    let projects = |app: &App| -> Vec<(String, usize)> {
        (app.agent_session_lines().into_iter())
            .filter_map(|l| match l {
                Line::Project { name, count, .. } => Some((name, count)),
                _ => None,
            })
            .collect()
    };
    let here = winc_editor::git::repo_name(&cwd);
    let named = |list: &[(&str, usize)]| -> Vec<(String, usize)> {
        (list.iter()).map(|(n, c)| ((*n).to_owned(), *c)).collect()
    };
    // 还没查到时各目录自成一组。
    let apart = named(&[
        (&here, 0),
        ("site", 1),
        ("web", 1),
        ("fix", 1),
        ("notes", 1),
    ]);
    assert_eq!(projects(&app), apart);

    let site = Some(PathBuf::from("F:/code/site"));
    let found = (folders.iter())
        .map(|dir| {
            (
                folder_key(Path::new(dir)),
                site.clone().filter(|_| *dir != "F:/notes"),
            )
        })
        .collect();
    app.agent_projects_found(found);
    assert_eq!(
        projects(&app),
        named(&[(&here, 0), ("site", 3), ("notes", 1)])
    );

    // 本窗口开着仓库的子目录：整个仓库的会话都在第一组，点了仍去各自的目录。
    app.agent_projects_found(vec![(folder_key(&cwd), site)]);
    assert_eq!(projects(&app), named(&[("site", 3), ("notes", 1)]));
    let lines = app.agent_session_lines();
    assert!(matches!(&lines[0], Line::Project { open: true, .. }));
    assert_eq!(
        lines[2].elsewhere(),
        Some(PathBuf::from("F:/code/site/web"))
    );

    // 仓库没了：重新各算各的。
    let gone = (folders.iter())
        .map(|dir| (folder_key(Path::new(dir)), None))
        .chain([(folder_key(&cwd), None)])
        .collect();
    app.agent_projects_found(gone);
    assert_eq!(projects(&app), apart);
}

#[test]
fn pins_and_asking_leave_the_project_count_and_unread_survives_folding() {
    use crate::app::agent::chat::saved;
    use crate::app::snapshot::{blank_app, shoot_if_asked};
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut app = blank_app(false);
    app.agent.chat.saved_loaded = true;
    let cwd = app.agent_cwd();
    for id in ["asking", "pinned", "live", "unread", "idle", "archive"] {
        let mut chat = Session::default();
        chat.backend = Backend::Claude;
        chat.dir = cwd.clone();
        chat.session = Some(id.into());
        chat.push_for_test(EntryKind::User, id);
        saved::remember(&chat, None);
        saved::edit(chat.backend, id, |r| {
            r.pinned = matches!(id, "asking" | "pinned" | "live");
            r.unread = id == "unread";
            r.archived = id == "archive";
        });
    }
    for (id, name, state) in [
        (1, "asking", TaskState::Asking),
        (2, "live", TaskState::Idle),
    ] {
        let mut row = live_row(id, &cwd.to_string_lossy(), name, state);
        row.session = Some(name.into());
        app.link
            .shared
            .agents
            .borrow_mut()
            .overview
            .sessions
            .push(row);
    }
    app.show_agent_tasks();
    app.refresh_agent_records();
    app.relayout();
    shoot_if_asked(&mut app, "agent-sessions-pinned");
    let lines = app.agent_session_lines();
    assert!(matches!(
        lines.as_slice(),
        [
            Line::Asking(1),
            Line::Live(_),
            Line::Pinned(2),
            Line::Live(_),
            Line::Saved(_),
            Line::Project { count: 2, .. },
            Line::Saved(_),
            Line::Saved(_),
            Line::Archived(1, false)
        ]
    ));
    app.open_agent_line(&lines[5]);
    let folded = app.agent_session_lines();
    assert_eq!(folded.len(), 8);
    assert!(matches!(&folded[6],Line::Saved(s) if s.record.unread));
    app.open_agent_line(&lines[8]);
    shoot_if_asked(&mut app, "agent-sessions-archived");
    saved::edit(Backend::Claude, "archive", |r| r.archived = false);
    shoot_if_asked(&mut app, "agent-sessions-archive-empty");
    app.open_cli_sessions();
    let cwd = app.agent_cwd();
    for backend in Backend::ALL {
        app.agent_sessions_listed(backend, &cwd, Ok(Vec::new()));
    }
    shoot_if_asked(&mut app, "agent-sessions-cli");
    saved::use_file_for_test(None);
}

#[test]
fn elapsed_only_wakes_for_a_visible_timer() {
    let start = std::time::Instant::now();
    let now = start + std::time::Duration::from_millis(2410);
    assert_eq!(super::elapsed_deadline(now, None), None);
    assert_eq!(
        super::elapsed_deadline(now, Some(start)),
        Some(start + std::time::Duration::from_secs(3))
    );
}
