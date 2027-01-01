//! 「从 Issue 新建」卡片的两页：宽窄、深浅各画一遍，查能点的地方和按键。没有事件循环，不会真的运行 `gh`。

use alula_host::pulls::GhError;
use tempfile::TempDir;

use crate::app::agent::new_chat::NewChatHit;

use super::*;
use crate::app::agent::chat::saved;
use crate::app::agent::tasks::TaskHit;
use crate::app::snapshot::{blank_app, shoot_sized};

const WIDE: (f32, f32) = (900.0, 820.0);

fn listing(rows: Result<Vec<Row>, Stop>) -> Listing {
    Listing {
        repos: vec!["me/app".into(), "them/app".into()],
        repo: "me/app".into(),
        rows,
        more: false,
    }
}

fn rows() -> Vec<Row> {
    let row = |number, title: &str, label: &str| Row {
        number,
        title: title.into(),
        labels: vec![label.into()],
        updated: 1,
    };
    vec![
        row(12, "登录过期后反复跳转", "bug"),
        row(7, &"一个很长的标题 ".repeat(12), "area: settings"),
        row(3, "支持指定行高", "enhancement"),
    ]
}

fn issue(lines: usize) -> Issue {
    Issue {
        repo: "them/app".into(),
        number: 12,
        title: "[Bug]: 登录过期后反复跳转 login loop".into(),
        author: "li".into(),
        open: false,
        body: "### 步骤\n\n打开以后等一个小时。\n".repeat(lines),
        comments: 3,
    }
}

fn staged(dark: bool) -> (App, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut app = blank_app(dark);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    (app, dir)
}

fn panel(app: &mut App) -> &mut IssuePanel {
    app.overlays.issues.as_mut().unwrap()
}

fn answer(app: &mut App, what: What) {
    let job = panel(app).job;
    app.issue_answered(IssueAnswer { job, what });
}

fn click(app: &mut App, hit: &IssueHit) {
    let found = panel(app).hits.iter().find(|(_, h)| h == hit);
    let rect = found.unwrap_or_else(|| panic!("没有 {hit:?}")).0;
    app.on_mouse_move(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    app.on_mouse_down(winit::event::MouseButton::Left);
    app.on_mouse_up(winit::event::MouseButton::Left);
}

fn numbers(app: &mut App) -> Vec<u64> {
    panel(app).rows().iter().map(|row| row.number).collect()
}

#[test]
fn both_pages_fit_in_both_themes() {
    for (dark, size, name) in [
        (false, WIDE, "issue-panel"),
        (true, WIDE, "issue-panel-dark"),
        (true, (380.0, 420.0), "issue-panel-small"),
    ] {
        let (mut app, _dir) = staged(dark);
        let shoot = |app: &mut App, page: &str| {
            shoot_sized(app, size, &format!("{name}-{page}"));
            let panel = panel(app);
            let card = panel.card;
            assert!(card.x >= 0.0 && card.right() <= size.0, "{page}: {card:?}");
            assert!(card.y >= 0.0 && card.bottom() <= size.1, "{page}: {card:?}");
            for (rect, hit) in &panel.hits {
                let inside = rect.x >= card.x && rect.right() <= card.right();
                assert!(inside && rect.bottom() <= card.bottom() + 0.5, "{hit:?}");
            }
        };
        app.open_issue_panel();
        shoot(&mut app, "listing");
        answer(
            &mut app,
            What::Listed(String::new(), Err(Stop::Gh(GhError::SignIn))),
        );
        shoot(&mut app, "stopped");
        answer(
            &mut app,
            What::Listed(String::new(), Ok(listing(Ok(Vec::new())))),
        );
        shoot(&mut app, "none");
        answer(
            &mut app,
            What::Listed(String::new(), Ok(listing(Ok(rows())))),
        );
        shoot(&mut app, "rows");
        click(&mut app, &IssueHit::Repos);
        shoot(&mut app, "repos");
        answer(&mut app, What::Read(Ok(issue(9))));
        shoot(&mut app, "confirm");
        panel(&mut app).confirm.as_mut().unwrap().unasked = true;
        shoot(&mut app, "unasked");
        saved::use_file_for_test(None);
    }
}

#[test]
fn new_chat_passes_the_selected_project_and_agent_to_issues() {
    let (mut app, dir) = staged(false);
    let project = dir.path().join("other");
    app.open_new_chat();
    app.press_new_chat(NewChatHit::Agent(Backend::Codex));
    app.press_new_chat(NewChatHit::Select(project.clone()));
    app.press_new_chat(NewChatHit::Issue);
    assert_eq!(panel(&mut app).project, project);
    answer(&mut app, What::Read(Ok(issue(9))));
    assert_eq!(
        panel(&mut app).confirm.as_ref().unwrap().backend,
        Backend::Codex
    );
    saved::use_file_for_test(None);
}

#[test]
fn there_are_two_visible_ways_in() {
    let (mut app, _dir) = staged(false);
    app.show_agent_tasks();
    shoot_sized(&mut app, WIDE, "issue-panel-entry");
    let press = |app: &mut App, rect: cpui_render::Rect| {
        app.on_mouse_move(rect.x + 4.0, rect.y + 4.0);
        app.on_mouse_down(winit::event::MouseButton::Left);
        app.on_mouse_up(winit::event::MouseButton::Left);
    };
    let (rect, _) = *(app.agent.tasks.hits.iter())
        .find(|(_, h)| *h == TaskHit::New)
        .unwrap();
    press(&mut app, rect);
    shoot_sized(&mut app, WIDE, "issue-panel-entry-new");
    let (rect, _) = *(app.overlays.new_chat.as_ref().unwrap().hits.iter())
        .find(|(_, h)| *h == NewChatHit::Issue)
        .unwrap();
    press(&mut app, rect);
    assert!(panel(&mut app).loading, "打开就去列");
    app.close_issue_panel();

    app.pick_place_for_test(2);
    assert!(app.overlays.issues.is_some());
    assert!(!app.agent.view.new_worktree, "不改当前的选择");
    saved::use_file_for_test(None);
}

#[test]
fn typing_filters_and_enter_goes_to_github() {
    let (mut app, _dir) = staged(false);
    app.open_issue_panel();
    let first = panel(&mut app).job;
    answer(
        &mut app,
        What::Listed(String::new(), Ok(listing(Ok(rows())))),
    );
    assert_eq!(numbers(&mut app), [12, 7, 3]);
    app.edit_field(|f| f.insert("行高"));
    assert_eq!(numbers(&mut app), [3]);
    app.edit_field(|f| {
        f.select_all();
        f.insert("BUG")
    });
    assert_eq!(numbers(&mut app), [12], "标签也算，不分大小写");

    app.press_issue(IssueHit::Find);
    assert!(panel(&mut app).loading && panel(&mut app).job != first);
    // 上一次的结果来晚了：不要。
    app.issue_answered(IssueAnswer {
        job: first,
        what: What::Read(Ok(issue(1))),
    });
    assert!(panel(&mut app).confirm.is_none());
    answer(
        &mut app,
        What::Listed("BUG".into(), Ok(listing(Ok(rows())))),
    );
    assert_eq!(numbers(&mut app).len(), 3, "GitHub 搜到的都列出来");

    // 换仓库：搜的字清掉。
    shoot_sized(&mut app, WIDE, "issue-panel-choose");
    click(&mut app, &IssueHit::Repos);
    shoot_sized(&mut app, WIDE, "issue-panel-choose");
    click(&mut app, &IssueHit::Repo(1));
    assert!(panel(&mut app).loading && panel(&mut app).search.text().is_empty());
    answer(&mut app, What::Read(Err(Stop::Pull(7))));
    assert_eq!(panel(&mut app).error, Some(Stop::Pull(7)));
    assert_eq!(numbers(&mut app).len(), 3, "列着的还在");
    saved::use_file_for_test(None);
}

#[test]
fn nothing_starts_before_the_button_is_pressed() {
    let (mut app, _dir) = staged(false);
    let before = app.focus;
    let chat = app.agent.chat.get().id;
    let actions = |app: &App| app.link.shared.agents.borrow_mut().take_actions();
    app.open_issue_panel();
    answer(&mut app, What::Read(Ok(issue(1))));
    shoot_sized(&mut app, WIDE, "issue-panel-start");
    let focus = |field| Focus::Agent(AgentFocus::Issue(field));
    assert_eq!(app.focus, focus(IssueField::Ask));
    // 写着要求时点外面不关。
    app.on_mouse_move(2.0, 400.0);
    app.on_mouse_down(winit::event::MouseButton::Left);
    app.on_mouse_up(winit::event::MouseButton::Left);
    assert!(app.overlays.issues.is_some());

    app.edit_field(|f| {
        f.select_all();
        f.insert(" ")
    });
    click(&mut app, &IssueHit::Start);
    assert!(panel(&mut app).confirm.as_ref().unwrap().error.is_some());
    app.edit_field(|f| f.insert("修好它"));
    let area = panel(&mut app).confirm.as_ref().unwrap().branch.view.area;
    app.on_mouse_move(area.x + 5.0, area.y + 5.0);
    app.on_mouse_down(winit::event::MouseButton::Left);
    app.on_mouse_up(winit::event::MouseButton::Left);
    assert_eq!(app.focus, focus(IssueField::Branch));
    app.edit_field(|f| {
        f.select_all();
        f.insert("a..b")
    });
    click(&mut app, &IssueHit::Start);
    assert!(app.overlays.issues.is_some() && actions(&app).is_empty());

    app.edit_field(|f| {
        f.select_all();
        f.insert("fix/login")
    });
    shoot_sized(&mut app, WIDE, "issue-panel-start");
    click(&mut app, &IssueHit::Agent(Backend::Codex));
    click(&mut app, &IssueHit::Start);
    let [TaskAction::StartIssue(order)] = &actions(&app)[..] else {
        panic!("应该交给核心");
    };
    assert_eq!(
        (order.ask.as_str(), order.branch.as_str()),
        ("修好它", "fix/login")
    );
    assert_eq!((order.backend, &order.issue), (Backend::Codex, &issue(1)));
    assert!(app.overlays.issues.is_none());
    assert_eq!((app.focus, app.agent.chat.get().id), (before, chat));
    saved::use_file_for_test(None);
}
