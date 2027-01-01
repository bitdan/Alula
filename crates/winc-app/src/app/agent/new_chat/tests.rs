//! 「新聊天」卡片：列哪些项目、选了以后在哪里开始、各个入口都点得到。

use super::*;
use crate::app::agent::chat::{EntryKind, Session, saved, saved_now};
use crate::app::agent::tasks::{TaskHit, TaskState, live_row};
use crate::app::snapshot::{blank_app, shoot_if_asked, shoot_sized};

fn has(app: &App, find: impl Fn(&NewChatHit) -> bool) -> bool {
    let panel = app.overlays.new_chat.as_ref().unwrap();
    panel.hits.iter().any(|(_, hit)| find(hit))
}

#[test]
fn both_new_chat_entries_offer_the_same_workspace_choices() {
    use crate::app::agent::chat::ChatHit;
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.config.agent.isolate = Some(false);
    app.press_agent_chat(ChatHit::New);
    let cwd = app.agent_cwd();
    let dir = cwd.join("feature");
    let tree = alula_workspace::Tree {
        path: dir.clone(),
        branch: "topic".into(),
        changes: Some(2),
        missing: false,
    };
    app.workspaces_found(cwd.clone(), ProjectTrees::Git(vec![tree]));
    app.workspaces_found(dir.clone(), ProjectTrees::Folder);
    shoot_sized(&mut app, (1280.0, 800.0), "new-chat-workspaces");
    for hit in [
        NewChatHit::Project(cwd.clone()),
        NewChatHit::NewTree(cwd.clone()),
        NewChatHit::Existing(dir, "topic".into()),
    ] {
        assert!(has(&app, |h| *h == hit), "{hit:?}");
    }
    app.press_new_chat(NewChatHit::NewTree(cwd.clone()));
    assert!(app.workspace_selected());
    assert!(app.agent.chat.get().task.is_none());
    app.config.agent.isolate = Some(true);
    app.open_new_chat();
    app.press_new_chat(NewChatHit::Project(cwd));
    assert!(!app.workspace_selected());
}

#[test]
fn a_tree_being_removed_cannot_be_reused() {
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    let cwd = app.agent_cwd();
    app.link
        .shared
        .agents
        .borrow_mut()
        .removing
        .push(alula_host::tasks::Removing {
            id: 99,
            dir: cwd.clone(),
            since: std::time::Instant::now(),
        });
    app.open_new_chat();
    app.press_new_chat(NewChatHit::Existing(cwd, "topic".into()));
    assert!(app.agent.chat.get().existing_tree.is_none());
}

#[test]
fn chat_branch_opens_the_live_task_menu() {
    use crate::app::agent::chat::ChatHit;
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    let dir = app.agent_cwd();
    let id = app.agent.chat.get().id;
    app.agent.chat.get_mut().task = Some(alula_host::tasks::TaskInfo {
        repo: dir.clone(),
        branch: "topic".into(),
        base: "main".into(),
    });
    let mut row = live_row(id, &dir.to_string_lossy(), "task", TaskState::Idle);
    row.branch = Some("topic".into());
    row.base = Some("main".into());
    app.link.shared.agents.borrow_mut().overview.sessions = vec![row];
    shoot_if_asked(&mut app, "chat-workspace-branch");
    let hit = ChatHit::Workspace(id);
    assert!(app.agent_chat_tip(hit).unwrap().1.contains("topic"));
    app.press_agent_chat(hit);
    assert!(app.overlays.context_menu.is_some());
}

#[test]
fn an_existing_tree_overrides_isolation_for_one_session() {
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    assert!(app.workspace_selected());
    app.open_new_chat();
    let cwd = app.agent_cwd();
    app.press_new_chat(NewChatHit::Existing(cwd.clone(), "topic".into()));
    assert!(!app.workspace_selected());
    assert_eq!(
        app.agent.chat.get().existing_tree,
        Some((cwd, "topic".into()))
    );
    app.new_agent_session();
    assert!(app.workspace_selected());
    app.config.agent.isolate = Some(false);
    assert!(!app.workspace_selected());
    app.pick_place_for_test(1);
    assert!(app.workspace_selected());
}

#[test]
fn opening_without_a_recent_chat_selects_automatic_mode_once() {
    let state = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(state.path().join("agent-chat.json")));
    let mut app = blank_app(false);
    app.load_agent_saved();
    app.agent.chat.get_mut().backend = Backend::Claude;
    assert_eq!(app.take_restore(), None);
    assert_eq!(app.agent.chat.get().mode().as_deref(), Some("acceptEdits"));
    app.agent.chat.get_mut().own_mode = Some(Some("plan".into()));
    app.new_agent_session();
    assert_eq!(app.agent.chat.get().mode().as_deref(), Some("plan"));
    saved::use_file_for_test(None);
}

#[test]
fn it_lists_projects_and_every_other_way_to_start() {
    let state = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(state.path().join("agent-chat.json")));
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    for (dir, id, ago) in [("F:/code/site", "1", 7200), ("F:/code/app", "2", 3600)] {
        let mut session = Session {
            backend: Backend::Claude,
            dir: dir.into(),
            session: Some(id.into()),
            ..Session::default()
        };
        session.push_for_test(EntryKind::User, id);
        saved::remember(&session, None);
        saved::edit(Backend::Claude, id, |r| r.updated = saved_now() - ago);
    }
    app.show_agent_tasks();
    app.relayout();
    shoot_if_asked(&mut app, "new-chat-before");
    let entry = |(_, hit): &&(Rect, TaskHit)| *hit == TaskHit::New;
    let rect = app.agent.tasks.hits.iter().find(entry).unwrap().0;
    assert!(app.click_agent_tasks(rect.x + 5.0, rect.y + 5.0));
    for (size, name) in [
        ((1280.0, 800.0), "new-chat"),
        ((420.0, 420.0), "new-chat-small"),
    ] {
        shoot_sized(&mut app, size, name);
        let card = app.overlays.new_chat.as_ref().unwrap().card;
        assert!(card.x >= 0.0 && card.right() <= size.0 && card.bottom() <= size.1);
    }
    shoot_sized(&mut app, (1280.0, 800.0), "new-chat-again");
    let cwd = app.agent_cwd();
    let panel = app.overlays.new_chat.as_ref().unwrap();
    let dirs: Vec<PathBuf> = panel.projects.iter().map(|(_, dir)| dir.clone()).collect();
    let others = ["F:/code/app", "F:/code/site"].map(PathBuf::from);
    assert_eq!(dirs[0], cwd, "本窗口的在最前");
    assert_eq!(dirs[1..], others, "其余最近用过的在前");
    for hit in [
        NewChatHit::Folder,
        NewChatHit::Issue,
        NewChatHit::Cli,
        NewChatHit::Pair,
        NewChatHit::Close,
    ] {
        assert!(has(&app, |h| *h == hit), "{hit:?}");
    }
    app.press_new_chat(NewChatHit::Issue);
    assert!(app.overlays.new_chat.is_none() && app.overlays.issues.is_some());
    saved::use_file_for_test(None);
}

#[test]
fn it_starts_with_the_chosen_agent_in_the_chosen_folder() {
    let state = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(state.path().join("agent-chat.json")));
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    let mut before = app.agent.chat.get().fresh();
    before.dir = app.agent_cwd();
    before.push_for_test(EntryKind::User, "原来的");
    let old = before.id;
    app.show_agent_session(before);

    app.open_new_chat();
    assert_eq!(
        app.overlays.new_chat.as_ref().unwrap().backend,
        Backend::Claude
    );
    app.press_new_chat(NewChatHit::Agent(Backend::Codex));
    let cwd = app.agent_cwd();
    app.press_new_chat(NewChatHit::Project(cwd));
    let chat = app.agent.chat.get();
    assert_ne!(chat.id, old);
    assert_eq!(chat.backend, Backend::Codex);
    assert_eq!(chat.mode().as_deref(), Some("auto"));
    assert!(chat.entries.is_empty());
    drop(chat);
    let hub = |app: &App| {
        app.link
            .shared
            .agents
            .borrow()
            .parked()
            .map(|s| s.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(hub(&app), [old], "原来的停放着");

    // 下次打开时默认用刚用过的；别的目录交给那个目录的窗口。
    app.open_new_chat();
    assert_eq!(
        app.overlays.new_chat.as_ref().unwrap().backend,
        Backend::Codex
    );
    app.press_new_chat(NewChatHit::Agent(Backend::Antigravity));
    let dir = state.path().to_path_buf();
    app.press_new_chat(NewChatHit::Project(dir.clone()));
    let mut hub = app.link.shared.agents.borrow_mut();
    let actions = hub.take_actions();
    let [TaskAction::Show { id, dir: to }] = actions.as_slice() else {
        panic!("{actions:?}");
    };
    assert_eq!(*to, dir);
    let next = hub.take_id(*id).unwrap();
    assert_eq!(next.workspace_isolate, Some(false));
    assert_eq!((next.backend, next.dir), (Backend::Antigravity, dir));
    drop(hub);
    saved::use_file_for_test(None);
}

#[test]
fn a_session_row_offers_its_menu_with_the_mouse() {
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    let here = app.agent_cwd().to_string_lossy().into_owned();
    let row = live_row(9, &here, "修复登录超时", TaskState::Idle);
    app.link.shared.agents.borrow_mut().overview.sessions = vec![row];
    app.show_agent_tasks();
    app.relayout();
    shoot_if_asked(&mut app, "chats-more-before");
    let find = |app: &App, more: bool| {
        let found = app.agent.tasks.hits.iter().find(|(_, hit)| match hit {
            TaskHit::More(_) => more,
            TaskHit::Line(line) => !more && line.is_session(),
            _ => false,
        });
        found.map(|(rect, _)| (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0))
    };
    assert!(find(&app, true).is_none(), "没碰到时不显示");
    let (x, y) = find(&app, false).unwrap();
    app.on_mouse_move(x, y);
    shoot_if_asked(&mut app, "chats-more");
    let (x, y) = find(&app, true).unwrap();
    assert!(app.click_agent_tasks(x, y));
    assert!(app.overlays.context_menu.is_some());
}
