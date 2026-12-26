//! 对话界面的样子：一段什么都有的对话，按宽窄和明暗各画一遍，顺带查几处能点的地方。

use alula_agent::chat::{Backend, Event, ToolAction, ToolOutcome, TurnUsage};
use cpui_render::Rect;

use super::*;
use crate::app::App;
use crate::app::snapshot::{blank_app, shoot_if_asked};

const ANSWER: &str = "两件事都做好了，各一个提交：\n\n- `fefd1e76a`：换 Agent 时权限只收紧\n- `2b0c0e7c6`：先总结再转交\n\n### 权限对应表\n\n| 换之前 | 换到 Claude | 换到 Codex |\n|---|---|---|\n| 计划 | 计划 | 计划 |\n| 先问再做 | 默认 | 只读 |\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\n要推送这个分支吗？";

/// 一问一答：两条命令、一次思考、改一个文件，再加回答。
fn talk(dark: bool, width: f32) -> App {
    let mut app = blank_app(dark);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    app.terminal.width = width;
    app.relayout();
    app.agent
        .chat
        .get_mut()
        .push(EntryKind::User, "把换 Agent 时的权限改成只收紧");
    app.agent.chat.get_mut().flow.begin_turn();
    let command = |command: &str, exit: i64| Event::ToolActivity {
        id: command.into(),
        action: ToolAction::Command(command.into()),
        outcome: Some(ToolOutcome {
            exit: Some(exit),
            status: if exit == 0 { "completed" } else { "failed" }.into(),
            output: "ok".into(),
        }),
    };
    for event in [
        Event::Thinking("先看看有哪些测试".into()),
        command("cargo test -p alula-agent", 0),
        Event::Text("主要代码读完了，接着改权限。".into()),
        command("cargo clippy", 101),
        Event::Text(ANSWER.into()),
        Event::TurnUsage(TurnUsage {
            input: 182_431,
            output: 2_310,
        }),
        Event::TurnDone {
            status: "completed".into(),
            error: None,
        },
    ] {
        app.agent_chat_event(event);
    }
    app
}

fn spot(app: &App, hit: ChatHit) -> Option<Rect> {
    (app.agent.view.hits.iter())
        .find(|(_, h)| *h == hit)
        .map(|h| h.0)
}

#[test]
fn the_talk_fits_wide_and_narrow_panels() {
    for (dark, width, name) in [
        (false, 480.0, "look"),
        (true, 480.0, "look-dark"),
        (false, 280.0, "look-narrow"),
        (false, 1000.0, "look-wide"),
    ] {
        let mut app = talk(dark, width);
        shoot_if_asked(&mut app, name);
        let view = &app.agent.view;
        let send = spot(&app, ChatHit::Send).unwrap();
        // 太宽时对话和输入框一起收在中间一栏。
        for run in &view.runs {
            assert!(run.rect.x >= view.area.x && run.rect.right() <= view.area.right());
            assert!(run.rect.w <= 780.0, "{name}: {:?}", run.rect);
        }
        assert!(send.right() <= view.area.right() - 12.0, "{name}");
    }
}

#[test]
fn a_button_goes_back_to_the_latest_message() {
    let mut app = talk(false, 480.0);
    for _ in 0..3 {
        app.agent.chat.get_mut().push(EntryKind::Agent, ANSWER);
    }
    shoot_if_asked(&mut app, "look-end");
    assert!(spot(&app, ChatHit::ToBottom).is_none());
    app.agent.view.follow = false;
    app.agent.view.scroll = 0.0;
    shoot_if_asked(&mut app, "look-scrolled");
    let button = spot(&app, ChatHit::ToBottom).unwrap();
    let (x, y) = (button.x + button.w / 2.0, button.y + button.h / 2.0);
    // 盖在对话上面：点到的是它，不是底下的东西。
    let hit = (app.agent.view.hits.iter()).find(|(r, _)| r.contains(x, y));
    assert_eq!(hit.map(|h| h.1), Some(ChatHit::ToBottom));
    app.press_agent_chat(ChatHit::ToBottom);
    shoot_if_asked(&mut app, "look-back");
    assert!(app.agent.view.scroll > 0.0);
    assert!(spot(&app, ChatHit::ToBottom).is_none());
}

#[test]
fn the_working_line_keeps_redrawing_only_while_busy() {
    let mut app = talk(false, 480.0);
    // 答完以后只为「几分钟前」重画，一分钟才一次。
    let soon = |app: &App| {
        let second = std::time::Instant::now() + std::time::Duration::from_secs(1);
        app.agent.elapsed_at.is_some_and(|at| at < second)
    };
    shoot_if_asked(&mut app, "look-idle");
    assert!(!soon(&app));
    app.agent.chat.get_mut().push(EntryKind::User, "再跑一遍");
    app.agent.chat.get_mut().flow.begin_turn();
    shoot_if_asked(&mut app, "look-busy");
    assert!(soon(&app));
}

#[test]
fn agents_have_icons_in_the_menu_and_an_empty_talk() {
    for (dark, name) in [(false, "look-agents"), (true, "look-agents-dark")] {
        let mut app = blank_app(dark);
        app.agent.chat.get_mut().saved_loaded = true;
        app.show_agent_chat_tab();
        shoot_if_asked(&mut app, &format!("{name}-empty"));
        let kind = MenuKind::Agent;
        let anchor = spot(&app, ChatHit::Menu(kind)).unwrap();
        app.toggle_agent_menu(kind, anchor);
        shoot_if_asked(&mut app, name);
        let icons: Vec<_> = (app.agent.view.menu.as_ref().unwrap().items.iter())
            .map(|i| i.icon)
            .collect();
        assert_eq!(icons, Backend::ALL.map(Some));
    }
    let mut app = talk(false, 480.0);
    app.agent.chat.get_mut().backend = Backend::Codex;
    shoot_if_asked(&mut app, "look-codex");
    let kind = MenuKind::More;
    let anchor = spot(&app, ChatHit::Menu(kind)).unwrap();
    app.toggle_agent_menu(kind, anchor);
    shoot_if_asked(&mut app, "look-more");
}
