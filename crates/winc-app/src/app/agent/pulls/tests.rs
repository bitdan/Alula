//! 「PR」卡片的各页：宽窄、深浅各画一遍，查能点的地方和按键。没有事件循环，不会真的运行 `gh`，也不
//! 会推送。

use alula_agent::chat::Backend;
use alula_host::pulls::test_support::{detail, ready};
use tempfile::TempDir;

use super::*;
use crate::app::agent::chat::{ChatHit, EntryKind, saved};
use crate::app::snapshot::{blank_app, shoot_if_asked, shoot_sized};

const WIDE: (f32, f32) = (900.0, 820.0);

fn link(number: u64) -> PullLink {
    PullLink::parse(&format!("https://github.com/me/app/pull/{number}")).unwrap()
}

/// 对话 `one` 开过 `pulls`，面板上正看着它。
fn staged(dark: bool, pulls: &[Pull]) -> (App, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    let mut app = blank_app(dark);
    let mut chat = app.agent.chat.get_mut();
    chat.saved_loaded = true;
    chat.backend = Backend::Claude;
    chat.session = Some("one".into());
    chat.push_for_test(EntryKind::User, "修登录");
    saved::remember(&chat, None);
    saved::edit(Backend::Claude, "one", |r| r.pulls = pulls.to_vec());
    app.agent.tasks.records.refresh_list();
    drop(chat);
    app.show_agent_chat_tab();
    (app, dir)
}

fn answer(app: &mut App, what: What) {
    let panel = app.overlays.pulls.as_ref().unwrap();
    let answer = PullAnswer {
        panel: panel.id,
        owner: panel.target.owner.clone(),
        what,
    };
    app.pull_answered(answer);
}

fn hits(app: &App) -> Vec<PullHit> {
    let panel = app.overlays.pulls.as_ref().unwrap();
    panel.hits.iter().map(|(_, hit)| hit.clone()).collect()
}

fn click(app: &mut App, hit: &PullHit) {
    let panel = app.overlays.pulls.as_ref().unwrap();
    let found = panel.hits.iter().find(|(_, h)| h == hit);
    let rect = found.unwrap_or_else(|| panic!("没有 {hit:?}")).0;
    app.on_mouse_move(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    app.on_mouse_down(winit::event::MouseButton::Left);
}

fn form(app: &mut App) -> &mut Form {
    app.overlays.pulls.as_mut().unwrap().form().unwrap()
}

fn watching(app: &mut App) -> &mut Watching {
    app.overlays.pulls.as_mut().unwrap().watching().unwrap()
}

/// 会话等着做的事。
fn actions(app: &App) -> Vec<TaskAction> {
    app.link.shared.agents.borrow_mut().take_actions()
}

#[test]
fn every_page_fits_in_both_themes() {
    for (dark, size, name) in [
        (false, WIDE, "pull-panel"),
        (true, WIDE, "pull-panel-dark"),
        (true, (380.0, 420.0), "pull-panel-small"),
    ] {
        let (mut app, _dir) = staged(dark, &[]);
        let shoot = |app: &mut App, page: &str| {
            shoot_sized(app, size, &format!("{name}-{page}"));
            let panel = app.overlays.pulls.as_ref().unwrap();
            let card = panel.card;
            assert!(card.x >= 0.0 && card.right() <= size.0, "{page}: {card:?}");
            assert!(card.y >= 0.0 && card.bottom() <= size.1, "{page}: {card:?}");
            for (rect, hit) in &panel.hits {
                let inside = rect.x >= card.x && rect.right() <= card.right();
                assert!(inside && rect.bottom() <= card.bottom() + 0.5, "{hit:?}");
            }
        };
        app.open_chat_pulls();
        shoot(&mut app, "looking");
        answer(&mut app, What::Looked(Err(Stop::Gh(GhError::SignIn))));
        shoot(&mut app, "stopped");
        assert!(hits(&app).contains(&PullHit::Look));
        answer(&mut app, What::Looked(Ok(ready())));
        shoot(&mut app, "form");
        form(&mut app).error = Some(Stop::Push("! [rejected] non-fast-forward".into()).text());
        shoot(&mut app, "form-error");

        let pull = Pull::new(link(7));
        answer(&mut app, What::Created(Ok(pull)));
        shoot(&mut app, "loading");
        let found = detail(&link(7), PullState::Open);
        answer(&mut app, What::Detail(link(7), Ok(found.clone())));
        shoot(&mut app, "checks");
        assert_eq!(app.chat_pulls().unwrap().len(), 1, "顶栏的图标跟着变");
        app.preview_handoff(handoff::opinions(&found).unwrap());
        shoot(&mut app, "preview");
        assert!(hits(&app).contains(&PullHit::Send));
        saved::use_file_for_test(None);
    }
}

#[test]
fn the_form_is_edited_before_anything_is_made() {
    let (mut app, _dir) = staged(false, &[]);
    let before = app.focus;
    // 顶栏上看得见的入口。
    shoot_sized(&mut app, WIDE, "pull-panel-entry");
    let view = &app.agent.view.hits;
    let (rect, _) = *view.iter().find(|(_, h)| *h == ChatHit::Pulls).unwrap();
    app.on_mouse_move(rect.x + 4.0, rect.y + 4.0);
    app.on_mouse_down(winit::event::MouseButton::Left);
    let page = &app.overlays.pulls.as_ref().unwrap().page;
    assert!(matches!(page, PullPage::Looking));

    answer(&mut app, What::Looked(Ok(ready())));
    shoot_sized(&mut app, WIDE, "pull-panel-edit");
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Pull(PullField::Title)));
    app.edit_field(|f| {
        f.select_all();
        f.insert("新标题")
    });
    // 点说明，光标到那里。
    let area = form(&mut app).body.view.area;
    app.on_mouse_move(area.x + 5.0, area.y + 5.0);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Pull(PullField::Body)));
    app.on_mouse_up(winit::event::MouseButton::Left);
    click(&mut app, &PullHit::Draft);
    let order = form(&mut app).order();
    assert_eq!(order.title, "新标题");
    assert!(order.body.starts_with("- fix: ") && order.draft && order.base == "main");

    // 写着字时点外面不关；没有标题时不能开。
    app.on_mouse_move(2.0, 400.0);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert!(app.overlays.pulls.is_some());
    put(&mut form(&mut app).title, " ");
    shoot_if_asked(&mut app, "pull-panel-no-title");
    assert!(!hits(&app).contains(&PullHit::Create));
    put(&mut form(&mut app).title, "新标题");
    shoot_if_asked(&mut app, "pull-panel-ready");

    click(&mut app, &PullHit::Create);
    assert!(form(&mut app).creating);
    shoot_if_asked(&mut app, "pull-panel-creating");
    assert!(!hits(&app).contains(&PullHit::Create), "不会点两次开两个");
    answer(&mut app, What::Created(Err(Stop::Changed)));
    shoot_if_asked(&mut app, "pull-panel-changed");
    // 重新看一遍，写好的字还在。
    click(&mut app, &PullHit::Look);
    assert_ne!(app.focus, Focus::Agent(AgentFocus::Pull(PullField::Body)));
    answer(&mut app, What::Looked(Ok(ready())));
    assert_eq!(form(&mut app).order(), order);

    app.close_pull_panel();
    assert_eq!(app.focus, before);
    saved::use_file_for_test(None);
}

#[test]
fn what_the_agent_writes_goes_into_the_form_unless_stopped() {
    let (mut app, _dir) = staged(false, &[]);
    app.open_chat_pulls();
    answer(&mut app, What::Looked(Ok(ready())));
    let written = || What::Written(Ok(("feat: x".into(), "because".into())));
    let old = form(&mut app).order();
    let stop = Arc::new(AtomicBool::new(false));
    form(&mut app).writing = Some(Arc::clone(&stop));
    app.press_pull(PullHit::StopWriting);
    assert!(stop.load(Ordering::Acquire));
    answer(&mut app, written());
    assert_eq!(form(&mut app).order(), old);

    form(&mut app).writing = Some(Arc::new(AtomicBool::new(false)));
    answer(&mut app, written());
    let new = form(&mut app).order();
    assert_eq!(
        (new.title.as_str(), new.body.as_str()),
        ("feat: x", "because")
    );

    // 关掉卡片也停下。
    let stop = Arc::new(AtomicBool::new(false));
    form(&mut app).writing = Some(Arc::clone(&stop));
    app.close_pull_panel();
    assert!(stop.load(Ordering::Acquire));
    saved::use_file_for_test(None);
}

#[test]
fn a_new_pull_request_is_remembered_even_if_the_card_is_closed() {
    let (mut app, _dir) = staged(false, &[]);
    app.open_chat_pulls();
    let panel = app.overlays.pulls.as_ref().unwrap();
    let made = |what| PullAnswer {
        panel: panel.id,
        owner: panel.target.owner.clone(),
        what,
    };
    let (late, old) = (
        made(What::Created(Ok(Pull::new(link(7))))),
        made(What::Looked(Ok(ready()))),
    );
    app.close_pull_panel();
    app.pull_answered(late);
    assert!(app.overlays.pulls.is_none());
    assert_eq!(saved::load_saved()[0].pulls, [Pull::new(link(7))]);

    // 上一张卡片的结果不会显示在这一张上；开过的直接看检查。
    app.open_chat_pulls();
    app.pull_answered(old);
    assert_eq!(watching(&mut app).link, link(7));
    saved::use_file_for_test(None);
}

#[test]
fn nothing_reaches_the_agent_before_the_preview_is_confirmed() {
    let pulls = [6, 7].map(|n| Pull::new(link(n)));
    let (mut app, _dir) = staged(false, &pulls);
    app.open_chat_pulls();
    assert_eq!(watching(&mut app).link, link(7), "先看最新的");
    let found = detail(&link(7), PullState::Open);
    answer(&mut app, What::Detail(link(7), Ok(found.clone())));
    shoot_sized(&mut app, WIDE, "pull-panel-hand");
    let check = PullHit::Web("https://github.com/me/app/actions/runs/1".into());
    click(&mut app, &check);
    let opened = app.agent.tasks.opened_pull.take();
    assert_eq!(
        opened.as_deref(),
        Some("https://github.com/me/app/actions/runs/1")
    );

    click(&mut app, &PullHit::HandChecks);
    assert!(watching(&mut app).gathering);
    let handoff = Handoff {
        text: "日志".into(),
        shown: "处理".into(),
    };
    answer(&mut app, What::Gathered(Ok(handoff.clone())));
    shoot_if_asked(&mut app, "pull-panel-hand-preview");
    click(&mut app, &PullHit::Back);
    assert!(actions(&app).is_empty());

    shoot_if_asked(&mut app, "pull-panel-hand-back");
    click(&mut app, &PullHit::HandReviews);
    let preview = watching(&mut app).preview.clone().unwrap();
    assert!(preview.text.contains("src/session/refresh.rs:42"));
    assert!(actions(&app).is_empty(), "看过才发");
    shoot_if_asked(&mut app, "pull-panel-hand-reviews");
    click(&mut app, &PullHit::Send);
    let id = app.agent.chat.get().id;
    let to = Addressee {
        id: Some(id),
        record: Some((Backend::Claude, "one".into())),
    };
    let handoff = Box::new(preview);
    assert_eq!(actions(&app), [TaskAction::HandOver { to, handoff }]);
    assert!(app.overlays.pulls.is_none());
    saved::use_file_for_test(None);
}

#[test]
fn checks_are_looked_at_again_only_in_the_foreground() {
    let (mut app, _dir) = staged(false, &[Pull::new(link(7))]);
    app.open_chat_pulls();
    let found = detail(&link(7), PullState::Open);
    let wait = found.again().unwrap();
    answer(&mut app, What::Detail(link(7), Ok(found)));
    app.agent.elapsed_at = None;
    app.settle_pull_panel();
    assert!(!watching(&mut app).loading, "没到时间");
    assert!(app.agent.elapsed_at.is_some(), "到时候会重画");

    watching(&mut app).looked = Instant::now().checked_sub(wait);
    app.window.focused = false;
    app.settle_pull_panel();
    assert!(!watching(&mut app).loading, "不在前台");
    app.window.focused = true;
    app.settle_pull_panel();
    assert!(watching(&mut app).loading);
    answer(&mut app, What::Detail(link(7), Err(GhError::Timeout)));
    watching(&mut app).looked = Instant::now().checked_sub(wait);
    app.settle_pull_panel();
    assert!(!watching(&mut app).loading, "出错后等用户重试");

    // 合并以后不再查，可以再开一个。
    let merged = detail(&link(7), PullState::Merged);
    answer(&mut app, What::Detail(link(7), Ok(merged)));
    shoot_sized(&mut app, WIDE, "pull-panel-merged");
    assert!(hits(&app).contains(&PullHit::Look));
    let info = saved::load_saved()[0].pulls[0].state();
    assert_eq!(info, Some(PullState::Merged), "列表里的跟着变");
    saved::use_file_for_test(None);
}
