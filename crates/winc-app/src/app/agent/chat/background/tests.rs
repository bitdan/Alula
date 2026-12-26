use std::time::Duration;

use alula_agent::chat::{Background, BackgroundEnd, BackgroundKind, Event};
use cpui_render::Rect;

use super::*;
use crate::app::App;
use crate::app::agent::chat::{ChatHit, EntryKind, Strip};
use crate::app::snapshot::{blank_app, shoot_if_asked};

fn start(app: &mut App, id: &str, title: &str, command: &str, ran: u64) {
    app.agent_chat_event(Event::Background(Background::Started {
        id: id.into(),
        kind: BackgroundKind::Command,
        title: title.into(),
        command: command.into(),
        ran: Duration::from_secs(ran),
    }));
}

fn end(app: &mut App, id: &str, end: BackgroundEnd, exit: Option<i64>, took: u64) {
    app.agent_chat_event(Event::Background(Background::Ended {
        id: id.into(),
        end,
        exit,
        error: None,
        took: Some(Duration::from_secs(took)),
        output: None,
    }));
}

/// 两个在跑、三个结束了，第一个在跑的有一段输出。
fn busy(dark: bool, width: f32) -> App {
    let mut app = blank_app(dark);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    app.terminal.width = width;
    app.relayout();
    app.agent
        .chat
        .get_mut()
        .push(EntryKind::User, "把开发服务器跑起来");
    let dev =
        "cd web && npm install --no-audit --no-fund && npm run dev -- --host 127.0.0.1 --port 5173";
    start(&mut app, "dev", "开发服务器", dev, 83);
    let delta: String = (1..=30)
        .map(|i| format!("[{i:02}] GET /index.html 200\n"))
        .collect();
    app.agent_chat_event(Event::CommandDelta {
        id: "dev".into(),
        delta,
    });
    start(&mut app, "watch", "", "cargo watch -x test", 9);
    start(&mut app, "ok", "Count to twenty", "seq 20", 0);
    start(
        &mut app,
        "bad",
        "构建安卓的开发包",
        "gradlew assembleDebug",
        0,
    );
    start(&mut app, "stop", "Sleep", "sleep 100", 0);
    end(&mut app, "ok", BackgroundEnd::Done, Some(0), 20);
    end(&mut app, "bad", BackgroundEnd::Failed, Some(1), 135);
    end(&mut app, "stop", BackgroundEnd::Stopped, None, 6);
    app
}

fn spot(app: &App, hit: ChatHit) -> Option<Rect> {
    (app.agent.view.hits.iter())
        .find(|(_, h)| *h == hit)
        .map(|h| h.0)
}

/// 用鼠标点 `hit`。
fn click(app: &mut App, hit: ChatHit) {
    let rect = spot(app, hit).unwrap_or_else(|| panic!("{hit:?}"));
    app.click_agent_chat(rect.x + 4.0, rect.y + rect.h / 2.0);
}

const STRIP: ChatHit = ChatHit::Strip(Strip::Background);

#[test]
fn the_list_opens_from_the_strip_in_both_themes_and_widths() {
    for (dark, width, name) in [
        (false, 480.0, "background"),
        (true, 480.0, "background-dark"),
        (false, 280.0, "background-narrow"),
    ] {
        let mut app = busy(dark, width);
        shoot_if_asked(&mut app, &format!("{name}-closed"));
        assert!(app.agent.view.background.card.is_none());
        click(&mut app, STRIP);
        shoot_if_asked(&mut app, name);
        let card = app.agent.view.background.card.unwrap();
        for key in 1..=5 {
            let row = spot(&app, ChatHit::Background(BackgroundHit::Toggle(key))).unwrap();
            assert!(row.y >= card.y && row.bottom() <= card.bottom());
        }
        // 只有在跑的能停止。
        let stops = [1, 2, 3]
            .map(|key| spot(&app, ChatHit::Background(BackgroundHit::Stop(key))).is_some());
        assert_eq!(stops, [true, true, false]);
        click(&mut app, ChatHit::Background(BackgroundHit::Toggle(1)));
        shoot_if_asked(&mut app, &format!("{name}-open"));
        assert!(app.agent.view.background.output.is_some());
        click(&mut app, STRIP);
        shoot_if_asked(&mut app, &format!("{name}-closed"));
        assert!(app.agent.view.background.card.is_none());
    }
}

#[test]
fn nothing_shows_without_tasks_and_clearing_closes_the_list() {
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    shoot_if_asked(&mut app, "background-none");
    assert!(spot(&app, STRIP).is_none());

    let mut app = busy(false, 480.0);
    app.press_agent_chat(STRIP);
    shoot_if_asked(&mut app, "background-list");
    click(&mut app, ChatHit::Background(BackgroundHit::Clear));
    shoot_if_asked(&mut app, "background-cleared");
    assert!(spot(&app, ChatHit::Background(BackgroundHit::Clear)).is_none());
    assert_eq!(app.agent.chat.get().background.running().count(), 2);
    end(&mut app, "dev", BackgroundEnd::Done, None, 90);
    end(&mut app, "watch", BackgroundEnd::Done, None, 90);
    shoot_if_asked(&mut app, "background-all-done");
    click(&mut app, ChatHit::Background(BackgroundHit::Clear));
    shoot_if_asked(&mut app, "background-gone");
    assert!(spot(&app, STRIP).is_none());
    assert_eq!(app.agent.view.strip, None);
}

#[test]
fn a_stop_that_failed_says_so_under_the_task() {
    let mut app = busy(false, 480.0);
    app.press_agent_chat(STRIP);
    shoot_if_asked(&mut app, "background-list");
    let before = app.agent.view.background.card.unwrap().h;
    // 没有进程，发不出去。
    click(&mut app, ChatHit::Background(BackgroundHit::Stop(1)));
    shoot_if_asked(&mut app, "background-stop-failed");
    assert!(app.agent.view.background.card.unwrap().h > before);
    let chat = app.agent.chat.get();
    let task = chat.background.get(1).unwrap();
    assert!(task.running() && task.stop_error.is_some());
}

#[test]
fn the_output_follows_the_end_until_it_is_scrolled_back() {
    let mut app = busy(false, 480.0);
    app.press_agent_chat(STRIP);
    app.press_agent_chat(ChatHit::Background(BackgroundHit::Toggle(1)));
    shoot_if_asked(&mut app, "background-follow");
    let view = &app.agent.view.background;
    let output = view.output.unwrap();
    assert_eq!((view.back, view.back_max), (0.0, 18.0));
    let over = (output.x + 4.0, output.y + 4.0);
    assert!(app.scroll_agent_background(over, -51.0));
    assert_eq!(app.agent.view.background.back, 3.0);
    shoot_if_asked(&mut app, "background-back");
    assert!(app.scroll_agent_background(over, 510.0));
    assert_eq!(app.agent.view.background.back, 0.0);
    assert!(!app.scroll_agent_background((0.0, 0.0), 51.0));
}

#[test]
fn an_open_list_redraws_only_while_something_runs() {
    let soon = |app: &App| {
        let second = std::time::Instant::now() + Duration::from_secs(1);
        app.agent.elapsed_at.is_some_and(|at| at < second)
    };
    let mut app = busy(false, 480.0);
    shoot_if_asked(&mut app, "background-list");
    assert!(!soon(&app), "列表收着");
    app.press_agent_chat(STRIP);
    shoot_if_asked(&mut app, "background-list");
    assert!(soon(&app));
    for id in ["dev", "watch"] {
        end(&mut app, id, BackgroundEnd::Done, None, 90);
    }
    app.agent.elapsed_at = None;
    shoot_if_asked(&mut app, "background-list");
    assert!(!soon(&app));
}

#[test]
fn another_conversation_starts_with_the_list_closed() {
    let mut app = busy(false, 480.0);
    app.press_agent_chat(STRIP);
    app.press_agent_chat(ChatHit::Background(BackgroundHit::Toggle(1)));
    let next = app.agent.chat.get().fresh();
    let old = app.swap_agent_session(next);
    assert_eq!(app.agent.view.background.open, None);
    assert_eq!(old.background.running().count(), 2, "停放着照样在跑");
}
