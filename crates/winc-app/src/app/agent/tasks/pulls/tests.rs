//! 会话列表里的 PR：图标、卡片和菜单，浅色和深色各画一遍。没有事件循环，不会真的运行 `gh`。

use std::path::Path;

use alula_agent::chat::Backend;
use alula_host::pulls::{PullInfo, PullState};
use tempfile::TempDir;

use super::*;
use crate::app::agent::chat::records::SessionTarget;
use crate::app::agent::chat::{EntryKind, Session, saved};
use crate::app::agent::tasks::TaskState;
use crate::app::agent::tasks::tests::live_row;
use crate::app::snapshot::{blank_app, shoot_if_asked};

fn pull(number: u64, info: Option<(PullState, &str)>) -> Pull {
    let url = format!("https://github.com/bitdan/Alula/pull/{number}");
    Pull {
        link: PullLink::parse(&url).unwrap(),
        info: info.map(|(state, title)| PullInfo {
            title: title.into(),
            state,
            added: 662,
            removed: number,
        }),
    }
}

fn save(dir: &Path, id: &str, pulls: Vec<Pull>) {
    let mut chat = Session {
        backend: Backend::Claude,
        dir: dir.to_path_buf(),
        session: Some(id.into()),
        ..Session::default()
    };
    chat.push_for_test(EntryKind::User, id);
    saved::remember(&chat, None);
    saved::edit(Backend::Claude, id, |r| r.pulls = pulls);
}

/// 列表里有开着的 `live`（四个 PR）、只有记录的 `one`（一个，没查到）和 `none`（没有）。
fn listed(dark: bool) -> (App, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut app = blank_app(dark);
    app.agent.chat.get_mut().saved_loaded = true;
    let cwd = app.agent_cwd();
    save(&cwd, "none", Vec::new());
    save(&cwd, "one", vec![pull(12, None)]);
    save(
        &cwd,
        "done",
        vec![pull(80, Some((PullState::Merged, "合并了的")))],
    );
    let four = vec![
        pull(85, Some((PullState::Closed, "feat: 换了做法，不要这个了"))),
        pull(
            87,
            Some((
                PullState::Merged,
                "feat: fork from any answer and show when it was given",
            )),
        ),
        pull(
            88,
            Some((
                PullState::Draft,
                "feat: copy, fork and date answers on the phone, with a very long title",
            )),
        ),
        pull(90, Some((PullState::Open, "feat: 会话列表里显示 PR"))),
    ];
    save(&cwd, "live", four);
    let mut row = live_row(1, &cwd.to_string_lossy(), "live", TaskState::Running);
    row.session = Some("live".into());
    app.link.shared.agents.borrow_mut().overview.sessions = vec![row];
    app.show_agent_tasks();
    app.relayout();
    shoot_if_asked(&mut app, "agent-pulls-list");
    (app, dir)
}

fn row(app: &App, title: &str) -> Rect {
    (app.agent.tasks.hits.iter())
        .find(|(_, hit)| match hit {
            TaskHit::Line(Line::Live(l)) => l.row.title == title,
            TaskHit::Line(Line::Saved(s)) => s.title == title,
            _ => false,
        })
        .unwrap()
        .0
}

/// 鼠标移到 `at`，停够了时间。
fn rest_at(app: &mut App, (x, y): (f32, f32), name: &str) {
    app.on_mouse_move(x, y);
    if let Some(since) = &mut app.overlays.tooltip.since {
        *since = since.checked_sub(Duration::from_secs(2)).unwrap();
    }
    shoot_if_asked(app, name);
}

fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn numbers(app: &App) -> Vec<u64> {
    let card = app.agent.tasks.pull_card.as_ref().unwrap();
    card.hits.iter().map(|(_, link)| link.number()).collect()
}

#[test]
fn resting_on_a_session_lists_its_pull_requests() {
    for (dark, name) in [(false, "agent-pulls"), (true, "agent-pulls-dark")] {
        let (mut app, _dir) = listed(dark);
        let live = row(&app, "live");
        app.on_mouse_move(center(live).0, center(live).1);
        shoot_if_asked(&mut app, &format!("{name}-soon"));
        assert!(app.agent.tasks.pull_card.is_none(), "刚碰到时不出");
        rest_at(&mut app, center(live), name);
        assert_eq!(numbers(&app), [90, 88, 87, 85], "最新的在前");
        let card = app.agent.tasks.pull_card.as_ref().unwrap().rect;
        assert!(card.x >= live.right() && card.right() <= app.layout.window.right());

        // 没有查到时照样有编号和链接。
        app.agent.tasks.pull_card = None;
        let at = center(row(&app, "one"));
        rest_at(&mut app, at, &format!("{name}-unknown"));
        assert_eq!(numbers(&app), [12]);
        app.agent.tasks.pull_card = None;
        let at = center(row(&app, "none"));
        rest_at(&mut app, at, &format!("{name}-none"));
        assert!(app.agent.tasks.pull_card.is_none());
        saved::use_file_for_test(None);
    }
}

#[test]
fn the_mouse_can_move_onto_the_card_and_open_one() {
    let (mut app, _dir) = listed(false);
    let live = row(&app, "live");
    rest_at(&mut app, center(live), "agent-pulls-card");
    let (rect, first) = {
        let card = app.agent.tasks.pull_card.as_ref().unwrap();
        (card.rect, card.hits[0].0)
    };
    // 经过中间的空隙，再到卡片上：一直开着。
    rest_at(
        &mut app,
        (live.right() + 2.0, center(live).1),
        "agent-pulls-gap",
    );
    assert!(
        app.agent
            .tasks
            .pull_card
            .as_ref()
            .unwrap()
            .leaving
            .is_none()
    );
    rest_at(&mut app, center(first), "agent-pulls-on-card");
    assert_eq!(app.agent.tasks.pull_card.as_ref().unwrap().rect, rect);
    let (x, y) = center(first);
    assert!(app.over_pull_row(x, y) && app.over_review_card(x, y));

    app.on_mouse_down(MouseButton::Left);
    let opened = app.agent.tasks.opened_pull.take();
    assert_eq!(
        opened.as_deref(),
        Some("https://github.com/bitdan/Alula/pull/90")
    );
    assert!(app.agent.tasks.pull_card.is_none());
    saved::use_file_for_test(None);
}

#[test]
fn the_card_leads_to_the_checks() {
    let (mut app, _dir) = listed(false);
    let live = center(row(&app, "live"));
    rest_at(&mut app, live, "agent-pulls-look");
    let look = app.agent.tasks.pull_card.as_ref().unwrap().look;
    rest_at(&mut app, center(look), "agent-pulls-look-on");
    assert!(app.over_pull_row(center(look).0, center(look).1));
    app.on_mouse_down(MouseButton::Left);
    assert!(app.agent.tasks.pull_card.is_none());
    let panel = app.overlays.pulls.as_ref().unwrap();
    assert_eq!(panel.pulls.len(), 4);
    saved::use_file_for_test(None);
}

#[test]
fn the_card_goes_away_a_moment_after_the_mouse_does() {
    let (mut app, _dir) = listed(false);
    let at = center(row(&app, "live"));
    rest_at(&mut app, at, "agent-pulls-before");
    let away = (
        app.layout.window.right() - 20.0,
        app.layout.window.bottom() - 60.0,
    );
    rest_at(&mut app, away, "agent-pulls-leaving");
    let card = app.agent.tasks.pull_card.as_mut().unwrap();
    card.leaving = Some(card.leaving.unwrap().checked_sub(LINGER).unwrap());
    assert!(app.agent.elapsed_at.is_some(), "到时候会重画");
    shoot_if_asked(&mut app, "agent-pulls-left");
    assert!(app.agent.tasks.pull_card.is_none());

    // 点会话打开它：卡片收起，鼠标不动就不再出来。
    let live = center(row(&app, "live"));
    rest_at(&mut app, live, "agent-pulls-again");
    assert!(app.agent.tasks.pull_card.is_some());
    assert!(!app.click_pull_card(MouseButton::Left, live.0, live.1));
    shoot_if_asked(&mut app, "agent-pulls-clicked");
    assert!(app.agent.tasks.pull_card.is_none());
    saved::use_file_for_test(None);
}

#[test]
fn the_menu_starts_with_opening_the_pull_request() {
    let (mut app, _dir) = listed(false);
    let pull = |which| MenuCommand::AgentSession(SessionCommand::Pull(which));
    let saved = |id: &str| {
        MenuTarget::AgentSession(SessionTarget {
            backend: Backend::Claude,
            session: id.into(),
        })
    };
    let entries = |app: &App| app.overlays.context_menu.as_ref().unwrap().entries.clone();
    let has_pull = |entries: &[MenuEntry]| {
        (entries.iter()).any(|e| {
            matches!(
                e,
                MenuEntry::Item(MenuCommand::AgentSession(SessionCommand::Pull(_)), _)
            ) || matches!(e, MenuEntry::Submenu(title, _) if title == t!("agent-pull-open"))
        })
    };

    // 开着的会话有四个：子菜单，最新的在前，写着编号和标题。
    app.open_context_menu(MenuTarget::AgentTask(1), (100.0, 100.0));
    shoot_if_asked(&mut app, "agent-pulls-menu");
    let menu = entries(&app);
    let MenuEntry::Submenu(title, items) = &menu[0] else {
        panic!("{menu:?}");
    };
    assert_eq!(title, t!("agent-pull-open"));
    assert_eq!(items[0], MenuEntry::Item(pull(Some(3)), true));
    assert_eq!(
        app.menu_label(pull(Some(3))).title,
        "#90 feat: 会话列表里显示 PR"
    );
    let long = app.menu_label(pull(Some(2))).title;
    assert!(long.ends_with('…') && long.chars().count() < 60, "{long}");
    app.run_agent_task_menu(pull(Some(0)), 1);
    let opened = app.agent.tasks.opened_pull.take();
    assert_eq!(
        opened.as_deref(),
        Some("https://github.com/bitdan/Alula/pull/85")
    );

    // 只有记录、只有一个：直接是一项。
    app.open_context_menu(saved("one"), (100.0, 100.0));
    assert_eq!(entries(&app)[0], MenuEntry::Item(pull(None), true));
    assert_eq!(app.menu_label(pull(None)).title, t!("agent-pull-open"));
    let MenuTarget::AgentSession(target) = saved("one") else {
        unreachable!()
    };
    app.run_agent_session_menu(pull(None), target);
    let opened = app.agent.tasks.opened_pull.take();
    assert_eq!(
        opened.as_deref(),
        Some("https://github.com/bitdan/Alula/pull/12")
    );

    app.open_context_menu(saved("none"), (100.0, 100.0));
    assert!(!has_pull(&entries(&app)), "没有 PR 时不显示");
    // 没开过的能从这里开，开过的看检查。
    let panel = |on| {
        MenuEntry::Item(
            MenuCommand::AgentSession(SessionCommand::PullPanel(on)),
            true,
        )
    };
    assert_eq!(entries(&app)[0], panel(false));
    app.open_context_menu(saved("one"), (100.0, 100.0));
    assert_eq!(entries(&app)[1], panel(true));
    saved::use_file_for_test(None);
}
