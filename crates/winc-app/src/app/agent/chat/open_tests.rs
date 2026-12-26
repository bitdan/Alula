//! 面板上什么都打开着时画一帧，再把能点的地方和右键菜单逐个做一遍。

use std::path::Path;

use alula_agent::chat::{
    Approval, ApprovalKind, Decision, Event, Question, QuestionItem, QuestionOption, Remember,
};
use winc_keymap::Action;

use super::{ChatHit, EntryKind, MenuKind};
use crate::app::agent::AgentFocus;
use crate::app::agent::hub::tests::opened;
use crate::app::agent::tasks::TaskCommand;
use crate::app::input::context_menu::MenuCommand;
use crate::app::snapshot::paint;
use crate::app::{App, Focus};
use crate::winc::Winc;

/// 面板上什么都打开着：审批、提问、改动、排队的话、搜索条和输入框下面的菜单。
fn everything_open(dir: &Path) -> App {
    let mut app = opened(dir);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    app.sync_agent_folder();
    app.agent
        .chat
        .get_mut()
        .push_for_test(EntryKind::User, "把登录改好");
    let file = dir.join("login.rs");
    std::fs::write(&file, "new\n").unwrap();
    for event in [
        Event::TurnStarted,
        Event::Text("登录改好了".into()),
        Event::Files(vec![alula_agent::chat::FileChange {
            path: file.display().to_string(),
            kind: "update".into(),
            original: Some("old\n".into()),
            written: Some("new\n".into()),
            diff: "@@ -1 +1 @@\n-old\n+new".into(),
        }]),
        Event::Approval(Approval {
            id: winc_config::Json::Number(1.0),
            what: ApprovalKind::Tool {
                name: "Bash".into(),
                detail: "cargo test".into(),
            },
            remember: Remember::No,
            decisions: vec![Decision::Allow, Decision::Deny],
        }),
        Event::Question(Question {
            id: winc_config::Json::Number(2.0),
            items: vec![QuestionItem {
                header: "颜色".into(),
                question: "用哪种颜色".into(),
                options: vec![QuestionOption {
                    label: "红".into(),
                    description: String::new(),
                }],
                multi: false,
                other: true,
                key: "color".into(),
            }],
        }),
    ] {
        app.agent_chat_event(event);
    }
    app.agent.chat.get_mut().queue_for_test("接着写测试");
    paint(&mut app);
    app.set_focus(Focus::Agent(AgentFocus::Input));
    assert!(app.run_action(Action::Find));
    app.on_ime(winit::event::Ime::Commit("登录".into()));
    app
}

#[test]
fn everything_open_at_once_draws_and_takes_every_action() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = everything_open(dir.path());
    let id = app.agent.chat.get().id;
    app.show_agent_tasks();
    paint(&mut app);
    let find = app.agent.view.find.as_ref().unwrap();
    assert!(find.total > 0);
    for kind in [
        MenuKind::Agent,
        MenuKind::Model,
        MenuKind::Mode,
        MenuKind::More,
    ] {
        let hits = &app.agent.view.hits;
        let Some((anchor, _)) = hits.iter().find(|(_, h)| *h == ChatHit::Menu(kind)) else {
            continue;
        };
        let anchor = *anchor;
        app.toggle_agent_menu(kind, anchor);
        paint(&mut app);
        assert!(app.agent.view.menu.is_some(), "{kind:?}");
        app.agent.view.menu = None;
    }
    let chat = app.agent.chat.get();
    assert_eq!((chat.approvals.len(), chat.questions.len()), (1, 1));
    assert_eq!((chat.changes.len(), chat.entries.is_empty()), (1, false));

    // 能点的地方都点一遍，每次重新画。
    let hits: Vec<_> = app.agent.view.hits.iter().map(|(_, h)| *h).collect();
    assert!(hits.contains(&ChatHit::Approve(Decision::Allow)));
    for hit in hits {
        let mut app = everything_open(dir.path());
        app.show_agent_tasks();
        paint(&mut app);
        app.press_agent_chat(hit);
        paint(&mut app);
    }

    // 会话列表里的右键菜单也是，正在看的和停放着的各一遍。
    for parked in [false, true] {
        for command in [
            TaskCommand::Open,
            TaskCommand::Fork,
            TaskCommand::Pin(true),
            TaskCommand::Unread(true),
            TaskCommand::Archive,
            TaskCommand::Rename,
            TaskCommand::Integrate,
            TaskCommand::Cleanup,
            TaskCommand::Stop,
            TaskCommand::Compare,
            TaskCommand::Remove,
            TaskCommand::Delete,
        ] {
            let mut winc = Winc::new(None, None);
            let key = winc.add_detached(everything_open(dir.path()));
            let app = winc.app(key);
            let id = app.agent.chat.get().id;
            if parked {
                app.new_agent_session();
                assert_ne!(app.agent.chat.get().id, id);
            }
            winc.settle_for_test();
            let app = winc.app(key);
            assert!(!app.agent_task_menu(id).is_empty());
            app.run_agent_task_menu(MenuCommand::AgentTask(command), id);
            winc.settle_for_test();
            paint(winc.app(key));
        }
    }
    assert_eq!(app.agent.chat.get().id, id);
}
