//! 对话搜索条的测试。

use std::cell::RefMut;

use alula_agent::chat::Backend;
use winc_keymap::Action;
use winit::event::Ime;
use winit::keyboard::{Key, ModifiersState, NamedKey};

use super::super::tools::Tool;
use super::super::{ChatHit, Entry, EntryKind};
use crate::app::agent::{AgentFocus, AgentHover};
use crate::app::snapshot::{blank_app, paint, shoot_if_asked};
use crate::app::{App, Focus, Hover};

fn chat_app(backend: Backend) -> App {
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.agent.chat.get_mut().backend = backend;
    app.agent.chat.get_mut().dir = app.agent_cwd();
    app.show_agent_chat_tab();
    app
}

fn tool(app: &mut App, title: &str, detail: &str) {
    app.agent.chat.get_mut().push(EntryKind::Tool, "");
    app.agent.chat.get_mut().entries.last_mut().unwrap().tool = Some(Box::new(Tool {
        title: title.into(),
        result: "0".into(),
        ok: true,
        detail: detail.into(),
        diff: false,
        file: None,
        edits: None,
        open: false,
        thinking: false,
    }));
}

/// 在搜索条里打字（经输入法提交）并画一帧。
fn find(app: &mut App, text: &str) {
    assert!(app.run_action(Action::Find));
    app.on_ime(Ime::Commit(text.into()));
    paint(app);
}

fn step(app: &mut App, shift: bool) {
    app.pointer.modifiers = if shift {
        ModifiersState::SHIFT
    } else {
        ModifiersState::empty()
    };
    assert!(app.agent_find_key(&Key::Named(NamedKey::Enter)));
    app.pointer.modifiers = ModifiersState::empty();
    paint(app);
}

/// 第几处、共几处。
fn count(app: &App) -> (usize, usize) {
    let find = app.agent.view.find.as_ref().unwrap();
    (find.index.map_or(0, |i| i + 1), find.total)
}

/// 当前一处画出来了，返回它离窗口顶上多远。
fn seen(app: &App) -> f32 {
    let view = &app.agent.view;
    let at = view.find.as_ref().unwrap().at.expect("当前一处没有位置");
    assert!(at >= 0.0 && at < view.transcript.h, "{at} 在可见处以外");
    view.transcript.y + at
}

fn entry(app: &mut App, index: usize) -> RefMut<'_, Entry> {
    let revision = app.agent.chat.get_mut().bump_revision();
    let chat = app.agent.chat.get_mut();
    let mut entry = RefMut::map(chat, |chat| &mut chat.entries[index]);
    entry.revision = revision;
    entry
}

#[test]
fn every_agent_finds_questions_answers_and_steps_and_shows_folded_ones() {
    for backend in Backend::ALL {
        let mut app = chat_app(backend);
        let long = "说明一下别的事情。\n\n".repeat(30);
        app.agent
            .chat
            .get_mut()
            .push(EntryKind::User, "请修复 Timeout 的问题");
        tool(&mut app, "$ rg timeout src", "src/a.rs: TIMEOUT = 3\n别的");
        tool(&mut app, "$ cargo test", "全部通过\nno timeout left");
        app.agent.chat.get_mut().push(EntryKind::Agent, &long);
        app.agent.chat.get_mut().push(
            EntryKind::Agent,
            "改好了：`timeout` 现在是 30 秒。\n\n| 名字 | 值 |\n|---|---|\n| timeout | 30 |",
        );
        paint(&mut app);
        assert!(app.agent.view.follow);

        // 从看得见的地方找起，大小写不分，收着的步骤也算。
        find(&mut app, "timeout");
        assert_eq!(app.focus, Focus::Agent(AgentFocus::Find));
        assert_eq!(count(&app).1, 6);
        assert_eq!(count(&app).0, 5);
        seen(&app);
        shoot_if_asked(&mut app, &format!("agent-find-{}", backend.name()));

        // 到头绕回去：第一处是最上面的提问。
        step(&mut app, false);
        assert_eq!(count(&app), (6, 6));
        step(&mut app, false);
        assert_eq!(count(&app), (1, 6));
        seen(&app);
        assert!(!app.agent.chat.get().entries[1].unfolded);

        // 折起来的步骤：先点开那一串，标题上的命中不用点开工具块，输出里的要点开。
        step(&mut app, false);
        assert!(app.agent.chat.get().entries[1].unfolded);
        assert!(!app.agent.chat.get().entries[1].tool.as_ref().unwrap().open);
        step(&mut app, false);
        assert!(app.agent.chat.get().entries[1].tool.as_ref().unwrap().open);
        assert!(!app.agent.chat.get().entries[2].tool.as_ref().unwrap().open);
        assert_eq!(count(&app), (3, 6));
        seen(&app);
        shoot_if_asked(&mut app, "agent-find-step");
        step(&mut app, false);
        assert_eq!(count(&app), (4, 6));
        assert!(app.agent.chat.get().entries[2].tool.as_ref().unwrap().open);
        seen(&app);
        step(&mut app, true);
        assert_eq!(count(&app), (3, 6));

        // 没有的字：不滚动，写「无结果」，按上一处、下一处没有反应。
        let scroll = app.agent.view.scroll;
        find(&mut app, "没有这个字");
        assert_eq!(count(&app), (0, 0));
        step(&mut app, false);
        assert_eq!(app.agent.view.scroll, scroll);
        // 再换一个词：从刚才那处附近接着找。
        find(&mut app, "TIME");
        assert_eq!(count(&app), (3, 6));

        assert!(app.agent_find_key(&Key::Named(NamedKey::Escape)));
        assert!(app.agent.view.find.is_none());
        assert_eq!(app.focus, Focus::Agent(AgentFocus::Input));
        paint(&mut app);
    }
}

#[test]
fn growing_answers_do_not_move_the_current_match() {
    let mut app = chat_app(Backend::Claude);
    for i in 0..30 {
        app.agent
            .chat
            .get_mut()
            .push(EntryKind::User, format!("问题 {i}"));
        app.agent
            .chat
            .get_mut()
            .push(EntryKind::Agent, "回答一段话，提到了目标。");
    }
    paint(&mut app);
    // 最后一处就在底部：回答增加时也停在这里，不跟着滚到底。
    find(&mut app, "目标");
    let last = app.agent.view.find.as_ref().unwrap().total;
    while count(&app).0 != last {
        step(&mut app, false);
    }
    let y = seen(&app);
    for i in 0..5 {
        let add = format!("\n\n又说了一遍目标 {i}。\n\n{}", "更多。\n\n".repeat(20));
        entry(&mut app, 59).text.push_str(&add);
        paint(&mut app);
        assert_eq!(count(&app), (last, last + i + 1));
        assert!((seen(&app) - y).abs() < 1.0);
    }
    // 只有一个工具块时找到它，后面再来一个就折成一串：仍然看得见，也没有动。
    tool(&mut app, "$ make 独特", "");
    paint(&mut app);
    find(&mut app, "独特");
    assert_eq!(count(&app), (1, 1));
    let y = seen(&app);
    tool(&mut app, "$ make install", "");
    app.agent
        .chat
        .get_mut()
        .push(EntryKind::Agent, "后面的话。\n\n".repeat(30));
    paint(&mut app);
    assert!((seen(&app) - y).abs() < 1.0);

    // 自己滚到底以后又跟着新内容走。
    let (x, y) = (app.agent.view.transcript.x + 5.0, y);
    let down = winit::event::MouseScrollDelta::LineDelta(0.0, -500.0);
    app.pointer.mouse = (x, y);
    assert!(app.agent_chat_wheel((x, y), down));
    paint(&mut app);
    assert!(app.agent.view.follow);
}

#[test]
fn the_shortcut_belongs_to_the_focused_side() {
    let mut app = chat_app(Backend::Codex);
    app.agent.chat.get_mut().push(EntryKind::User, "你好");
    paint(&mut app);
    app.set_focus(Focus::Editor);
    app.run_action(Action::Find);
    assert!(app.agent.view.find.is_none());

    app.set_focus(Focus::Agent(AgentFocus::Input));
    assert!(app.run_action(Action::Find));
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Find));
    // 组字期间不找，提交了才找。
    app.on_ime(Ime::Preedit("ni hao".into(), None));
    paint(&mut app);
    assert_eq!(count(&app), (0, 0));
    app.on_ime(Ime::Commit("你好".into()));
    paint(&mut app);
    assert_eq!(count(&app), (1, 1));
    assert!(app.ime.cursor.is_some());

    // 换到输入框再按一次，回到搜索条，字还在。
    app.set_focus(Focus::Agent(AgentFocus::Input));
    assert!(app.run_action(Action::Find));
    assert_eq!(app.agent.view.find.as_ref().unwrap().field.text(), "你好");
    // 换一段会话：搜索条收起来，焦点不留在没有的框里。
    app.new_agent_session();
    app.settle_focus();
    assert!(app.agent.view.find.is_none());
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Input));
}

#[test]
fn the_mouse_opens_steps_and_closes_and_narrow_panels_fit() {
    let mut app = chat_app(Backend::Antigravity);
    app.agent
        .chat
        .get_mut()
        .push(EntryKind::User, "把超时改成 30 秒，超时后重试");
    let command = format!("$ cargo test {} -- 超时_后面", "--package winc ".repeat(8));
    tool(&mut app, &command, "");
    app.agent.chat.get_mut().push(
        EntryKind::Agent,
        "| 项目 | 说明 |\n|---|---|\n| 登录 | 请求在很久没有回应的时候会算作超时然后重新发送 |",
    );
    paint(&mut app);
    let press = |app: &mut App, hit| {
        let rect = app.agent_hit_rect(hit).unwrap();
        let (x, y) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        let hover = app.hover_at(x, y);
        assert_eq!(hover, Hover::Agent(AgentHover::Chat(hit)));
        assert!(hover.has_tooltip());
        assert!(!app.agent_chat_tip(hit).unwrap().1.is_empty());
        assert!(app.click_agent_chat(x, y));
        paint(app);
    };
    press(&mut app, ChatHit::Find);
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Find));
    app.on_ime(Ime::Commit("超时".into()));
    for (width, name) in [(480., "normal"), (280., "narrow")] {
        app.terminal.width = width;
        app.relayout();
        paint(&mut app);
        assert_eq!(count(&app).1, 4);
        while count(&app).0 != 3 {
            press(&mut app, ChatHit::FindNext);
        }
        seen(&app);
        shoot_if_asked(&mut app, &format!("agent-find-{name}"));
        let bar = app.agent.view.find.as_ref().unwrap().field.view.area;
        assert!(bar.w > 60.0, "{bar:?}");
    }
    press(&mut app, ChatHit::FindNext);
    assert_eq!(count(&app), (4, 4));
    press(&mut app, ChatHit::FindPrevious);
    assert_eq!(count(&app), (3, 4));
    // 点输入框、再点搜索条里的字：焦点跟着走。
    let input = app.agent.view.input.view.area;
    app.click_agent_chat(input.x + 2.0, input.y + 2.0);
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Input));
    let field = app.agent.view.find.as_ref().unwrap().field.view.area;
    app.click_agent_chat(field.x + 2.0, field.y + field.h / 2.0);
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Find));
    press(&mut app, ChatHit::FindClose);
    assert!(app.agent.view.find.is_none());
}

#[test]
fn long_chats_stay_fast() {
    let mut app = chat_app(Backend::Claude);
    let line = "src/main.rs:12: 普通的一行输出 with some words in it\n";
    for i in 0..800 {
        app.agent
            .chat
            .get_mut()
            .push(EntryKind::User, format!("问题 {i}"));
        tool(&mut app, &format!("$ cmd {i}"), &line.repeat(100));
        tool(&mut app, &format!("$ more {i}"), &line.repeat(100));
        app.agent
            .chat
            .get_mut()
            .push(EntryKind::Agent, "一段不长的回答，说到 words。");
    }
    paint(&mut app);
    let time = |app: &mut App| {
        let start = std::time::Instant::now();
        paint(app);
        start.elapsed()
    };
    let base = time(&mut app);
    assert!(app.run_action(Action::Find));
    app.on_ime(Ime::Commit("words".into()));
    let first = time(&mut app);
    assert_eq!(count(&app).1, 800 * 201);
    // 回答还在增加：只重找最后一段。
    let last = app.agent.chat.get().entries.len() - 1;
    let mut grown = std::time::Duration::ZERO;
    for _ in 0..5 {
        entry(&mut app, last).text.push_str("更多 words");
        grown = grown.max(time(&mut app));
    }
    let start = std::time::Instant::now();
    step(&mut app, true);
    let stepped = start.elapsed();
    println!("平时 {base:?}，第一次找 {first:?}，增加时 {grown:?}，换一处 {stepped:?}");
    // 测试版没有优化，只防住每帧从头找这种量级的变慢。
    assert!(grown < first / 2 + base * 3, "{grown:?} {first:?} {base:?}");
}

#[test]
#[ignore = "manual timing comparison"]
fn ten_thousand_messages() {
    let mut app = chat_app(Backend::Claude);
    for i in 0..5000 {
        let mut chat = app.agent.chat.get_mut();
        chat.push(EntryKind::User, format!("问题 {i}"));
        chat.push(
            EntryKind::Agent,
            format!("回答 {i}，这里有一些 **Markdown** 和 `code`。\n第二行解释具体做法。"),
        );
    }
    let measure = |app: &mut App| {
        let start = std::time::Instant::now();
        paint(app);
        start.elapsed()
    };
    let open = measure(&mut app);
    app.agent.view.follow = false;
    let mut scroll = Vec::new();
    for _ in 0..21 {
        app.agent.view.scroll -= 120.;
        scroll.push(measure(&mut app));
    }
    app.agent.view.follow = true;
    let mut stream = Vec::new();
    for _ in 0..21 {
        entry(&mut app, 9999).text.push_str("更多");
        stream.push(measure(&mut app));
    }
    scroll.sort();
    stream.sort();
    println!(
        "open {open:?}, scroll {:?}, stream {:?}",
        scroll[10], stream[10]
    );
}

#[test]
fn virtual_transcript_finds_unseen_messages_and_keeps_the_reader_in_place() {
    use crate::view::agent_chat::row_count;
    let mut app = chat_app(Backend::Claude);
    for i in 0..600 {
        app.agent
            .chat
            .get_mut()
            .push(EntryKind::Agent, format!("第 {i} 段\n第二行\n第三行"));
    }
    paint(&mut app);
    assert!(row_count(&app.agent.view, 3).is_none());
    assert!(row_count(&app.agent.view, 599).is_some());
    app.agent.view.follow = false;
    app.agent.view.scroll *= 0.5;
    paint(&mut app);
    let top = app.agent.view.runs.first().unwrap().entry;
    assert!((1..590).contains(&top));
    entry(&mut app, 599).text.push_str("正在回答");
    paint(&mut app);
    assert_eq!(app.agent.view.runs.first().unwrap().entry, top);
    find(&mut app, "第 3 段");
    assert_eq!(count(&app), (1, 1));
    seen(&app);
    assert!(app.agent.view.runs.iter().any(|r| r.entry == 3));
}

#[test]
fn selecting_across_a_gap_in_the_layout_keeps_every_paragraph() {
    use super::super::ChatPoint;
    let mut app = chat_app(Backend::Claude);
    for i in 0..300 {
        app.agent
            .chat
            .get_mut()
            .push(EntryKind::Agent, format!("line {i}"));
    }
    paint(&mut app);
    app.agent.view.sel = Some((
        ChatPoint {
            entry: 0,
            row: 0,
            ch: 0,
        },
        ChatPoint {
            entry: 299,
            row: 0,
            ch: 8,
        },
    ));
    paint(&mut app);
    let expected = (0..300)
        .map(|i| format!("line {i}"))
        .collect::<Vec<_>>()
        .join("\n\n");
    assert_eq!(
        app.agent_selected_text().as_deref(),
        Some(expected.as_str())
    );
}
