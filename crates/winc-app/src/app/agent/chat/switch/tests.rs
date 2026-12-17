//! 同一个目录的几段会话：同时回答互不影响、菜单里换来换去、重启后从记录续上。进程那条用
//! `hub::tests` 里假的 `claude`。

use std::path::Path;
use std::time::{Duration, Instant};

use cpui_render::Rect;

use super::*;
use crate::app::agent::chat::EntryKind;
use crate::app::agent::chat::saved::{remember, use_file_for_test};
use crate::app::agent::hub::tests::{opened, says, start_two_turns};
use crate::winc::Winc;

fn open_sessions_menu(app: &mut App) -> Vec<MenuItem> {
    app.agent.view.menu = None;
    app.toggle_agent_menu(MenuKind::Sessions, Rect::new(0.0, 0.0, 10.0, 10.0));
    // 「更多」里的几行总在最后，另外测。
    let items = &app.agent.view.menu.as_ref().unwrap().items;
    (items.iter())
        .filter(|i| i.row.fold.is_none())
        .cloned()
        .collect()
}

#[test]
fn two_sessions_in_one_folder_answer_side_by_side_and_keep_their_drafts() {
    let dir = tempfile::tempdir().unwrap();
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(opened(dir.path()));
    let app = winc.app(a);
    start_two_turns(app, dir.path());
    let one = app.agent.chat.id;
    app.agent.view.input.set_text("草稿一");

    // 「＋」：第一段停放起来接着跑，第二段从空白开始。
    app.new_agent_session();
    let two = app.agent.chat.id;
    assert_ne!(one, two);
    assert!(app.agent.view.input.text().is_empty());
    assert!(app.agent.chat.entries.is_empty());
    start_two_turns(app, dir.path());
    app.agent.view.input.set_text("草稿二");
    assert_eq!(app.link.shared.agents.borrow().active(), 1, "第一段在后台");

    let start = Instant::now();
    loop {
        let busy = winc.app(a).agent.chat.active() || {
            let hub = winc.app(a).link.shared.agents.borrow();
            hub.in_dir(dir.path()).any(Session::active)
        };
        if !busy {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "没有答完");
        std::thread::sleep(Duration::from_millis(50));
        winc.agent_session_for_test(one);
        winc.agent_session_for_test(two);
    }

    // 菜单：正在看的第二段，下面是停放着的第一段；点它换过去，草稿跟着换。
    let app = winc.app(a);
    let items = open_sessions_menu(app);
    assert_eq!(items.len(), 2);
    assert!(items[0].checked && !items[1].checked);
    assert_eq!(items[1].label, "问一");
    assert_eq!(app.agent.view.switches[1], SwitchTo::Parked(one));
    app.pick_agent_menu(1);
    assert_eq!(app.agent.chat.id, one);
    assert_eq!(app.agent.view.input.text(), "草稿一");
    assert!(app.agent.view.menu.is_none());

    let talk = [
        (EntryKind::User, "问一"),
        (EntryKind::Agent, "one"),
        (EntryKind::User, "问二"),
        (EntryKind::Agent, "two"),
    ]
    .map(|(k, t)| (k, t.to_owned()));
    assert_eq!(says(&app.agent.chat), talk, "两段互不影响");
    let parked = app.link.shared.agents.borrow_mut().take_id(two).unwrap();
    assert_eq!(says(&parked), talk);
    assert_eq!(parked.draft.as_ref().unwrap().0.text(), "草稿二");
    app.stop_agent_session();
}

#[test]
fn a_new_session_reuses_an_untouched_one_and_blank_ones_are_not_kept() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path());
    app.sync_agent_folder();
    let first = app.agent.chat.id;
    app.new_agent_session();
    assert_eq!(app.agent.chat.id, first, "还什么都没做：就用它");
    assert_eq!(app.agent.chat.restore, Restore::Nothing, "也不再续上记录");

    app.agent.chat.push_for_test(EntryKind::User, "问过了");
    app.new_agent_session();
    let second = app.agent.chat.id;
    assert_ne!(second, first);
    // 空白的第二段换下来时不留。
    app.pick_agent_menu_for_test(1);
    assert_eq!(app.agent.chat.id, first);
    assert!(
        app.link
            .shared
            .agents
            .borrow_mut()
            .take_id(second)
            .is_none()
    );
}

#[test]
fn every_saved_session_of_the_folder_can_be_resumed_after_a_restart() {
    let state = tempfile::tempdir().unwrap();
    use_file_for_test(Some(state.path().join("agent-chat.json")));
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    // 上次退出前记下的三段：两段在这个目录。
    for (folder, backend, id, title) in [
        (dir.path(), Backend::Claude, "c1", "旧的"),
        (other.path(), Backend::Claude, "x", "别的目录"),
        (dir.path(), Backend::Codex, "x1", "新的"),
    ] {
        let mut session = Session {
            backend,
            dir: folder.to_path_buf(),
            session: Some(id.into()),
            ..Session::default()
        };
        session.push_for_test(EntryKind::User, title);
        remember(&session, None);
    }

    let mut app = opened(dir.path());
    app.sync_agent_folder();
    // 窗口刚打开时续上最近一段（Agent 是选的那个时）。
    assert_eq!(app.agent.chat.restore, Restore::Latest);
    assert_eq!(app.latest_agent_record().as_deref(), Some("c1"));
    let items = open_sessions_menu(&mut app);
    let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels[1..], ["新的", "旧的"], "最近用过的在前");

    // 选 Codex 那段：另开一段，Agent 换成 Codex，启动时续上它。
    app.pick_agent_menu(1);
    let chat = &app.agent.chat;
    assert_eq!(chat.backend, Backend::Codex);
    assert_eq!(chat.restore, Restore::Id("x1".into()));
    assert_eq!(chat.title().as_deref(), Some("新的"));
    assert!(Path::new(&chat.dir) == app.agent_cwd());

    // 续上以后它就不再算只有记录的那种。
    app.agent.chat.session = Some("x1".into());
    let items = open_sessions_menu(&mut app);
    let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels, ["新的", "旧的"]);
    use_file_for_test(None);
}

impl App {
    /// 打开会话菜单，选第 `index` 项。
    fn pick_agent_menu_for_test(&mut self, index: usize) {
        open_sessions_menu(self);
        self.pick_agent_menu(index);
    }
}

fn record(dir: &Path, backend: Backend, id: &str, title: &str) {
    let mut session = Session {
        backend,
        dir: dir.to_path_buf(),
        session: Some(id.into()),
        ..Session::default()
    };
    session.push_for_test(EntryKind::User, title);
    remember(&session, None);
}

fn labels(app: &App) -> Vec<&str> {
    let items = &app.agent.view.menu.as_ref().unwrap().items;
    (items.iter())
        .filter(|i| i.row.fold.is_none())
        .map(|i| i.label.as_str())
        .collect()
}

#[test]
fn searching_and_all_projects_find_sessions_of_every_agent() {
    let state = tempfile::tempdir().unwrap();
    use_file_for_test(Some(state.path().join("agent-chat.json")));
    let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    record(other.path(), Backend::Codex, "o", "别处的登录问题");
    record(dir.path(), Backend::Claude, "a", "修复登录超时");
    record(dir.path(), Backend::Codex, "b", "README 末尾加一行");
    record(dir.path(), Backend::Antigravity, "c", "Fix the build");
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(opened(dir.path()));
    let app = winc.app(a);
    app.sync_agent_folder();
    app.agent.chat.saved_loaded = true;
    app.agent.chat.push_for_test(EntryKind::User, "现在这段");
    open_sessions_menu(app);
    assert_eq!(
        labels(app),
        [
            "现在这段",
            "Fix the build",
            "README 末尾加一行",
            "修复登录超时"
        ]
    );
    let items = app.agent.view.menu.as_ref().unwrap().items.clone();
    let headings: Vec<usize> = (items.iter().enumerate())
        .filter(|(_, i)| i.row.heading.is_some())
        .map(|(at, _)| at)
        .collect();
    assert_eq!(headings, [0, 1, 4], "进行中、最近、更多");
    assert_eq!(items.len(), 4 + Backend::ALL.len());

    assert!(app.type_into_history(Some("登录")));
    assert_eq!(labels(app), ["修复登录超时"]);
    assert_eq!(app.agent.view.menu.as_ref().unwrap().items.len(), 1);
    app.toggle_agent_session_scope();
    assert_eq!(labels(app), ["修复登录超时", "别处的登录问题"]);

    // 别的项目的交给那个目录的窗口。
    app.pick_agent_menu(1);
    winc.settle_for_test();
    assert!(winc.app(a).agent.chat.session.is_none(), "本窗口不动");
    let b = winc.add_detached(opened(other.path()));
    winc.settle_for_test();
    let chat = &winc.app(b).agent.chat;
    assert_eq!(chat.backend, Backend::Codex);
    assert_eq!(chat.title().as_deref(), Some("别处的登录问题"));
    use_file_for_test(None);
}

#[test]
fn more_lists_what_the_agent_kept_itself_without_repeating() {
    use crate::app::agent::chat::picker::Own;
    use winc_agent::chat::SessionInfo;
    let state = tempfile::tempdir().unwrap();
    use_file_for_test(Some(state.path().join("agent-chat.json")));
    let dir = tempfile::tempdir().unwrap();
    record(dir.path(), Backend::Codex, "a", "聊过的");
    let mut app = opened(dir.path());
    app.sync_agent_folder();
    open_sessions_menu(&mut app);
    let at = (app.agent.view.switches.iter())
        .position(|to| *to == SwitchTo::Own(Backend::Codex))
        .unwrap();
    app.pick_agent_menu(at);
    assert!(app.agent.view.menu.is_some(), "菜单还开着");
    assert_eq!(
        app.agent.view.picker.own(Backend::Codex),
        Some(&Own::Loading)
    );
    let info = |id: &str, title: &str| SessionInfo {
        id: id.into(),
        title: title.into(),
        updated: 5,
    };
    let list = vec![info("a", "聊过的"), info("z", "命令行里聊的")];
    // 别的目录的结果不要。
    app.agent_sessions_listed(Backend::Codex, Path::new("nowhere"), Ok(list.clone()));
    assert_eq!(
        app.agent.view.picker.own(Backend::Codex),
        Some(&Own::Loading)
    );
    let cwd = app.agent_cwd();
    app.agent_sessions_listed(Backend::Codex, &cwd, Ok(list));
    let items = &app.agent.view.menu.as_ref().unwrap().items;
    assert_eq!(items[at + 1].label, "命令行里聊的");
    assert!(items[at + 1].row.child);
    assert!(items[at + 2].row.fold.is_some(), "只多出一段");
    app.pick_agent_menu(at + 1);
    assert_eq!(app.agent.chat.restore, Restore::Id("z".into()));
    use_file_for_test(None);
}

#[test]
fn a_row_can_be_renamed_and_taken_off_the_list() {
    use crate::app::agent::chat::picker::{SessionCommand, SessionTarget};
    use crate::app::input::context_menu::MenuCommand;
    let state = tempfile::tempdir().unwrap();
    use_file_for_test(Some(state.path().join("agent-chat.json")));
    let dir = tempfile::tempdir().unwrap();
    record(dir.path(), Backend::Codex, "a", "第一段");
    record(dir.path(), Backend::Claude, "b", "第二段");
    let mut app = opened(dir.path());
    app.sync_agent_folder();
    app.rename_agent_record(Backend::Codex, "a", " 修登录 \n");
    open_sessions_menu(&mut app);
    assert_eq!(labels(&app)[1..], ["第二段", "修登录"]);

    let remove = || MenuCommand::AgentSession(SessionCommand::Remove);
    app.run_agent_session_menu(remove(), SessionTarget::Saved(Backend::Claude, "b".into()));
    assert_eq!(labels(&app)[1..], ["修登录"], "菜单还开着，少了一行");

    // 停放着、闲着的也能移除；正在看的不能。
    app.agent.chat.session = Some("live".into());
    app.agent.chat.push_for_test(EntryKind::User, "停放的");
    remember(&app.agent.chat, None);
    let id = app.agent.chat.id;
    let on = |app: &App, id: u64| {
        let menu = app.agent_session_context_menu(&SessionTarget::Open(id));
        matches!(
            menu[1],
            crate::app::input::context_menu::MenuEntry::Item(_, true)
        )
    };
    assert!(!on(&app, id));
    app.new_agent_session();
    assert!(on(&app, id));
    app.run_agent_session_menu(remove(), SessionTarget::Open(id));
    open_sessions_menu(&mut app);
    assert_eq!(labels(&app)[1..], ["修登录"]);
    use_file_for_test(None);
}

#[test]
fn the_session_menu_scrolls_to_the_row_the_keyboard_is_on() {
    use crate::app::snapshot::{blank_app, shoot_if_asked};
    let state = tempfile::tempdir().unwrap();
    use_file_for_test(Some(state.path().join("agent-chat.json")));
    let mut app = blank_app(false);
    app.agent.chat.saved_loaded = true;
    let dir = app.agent_cwd();
    for i in 0..40 {
        let backend = Backend::ALL[i % 3];
        record(&dir, backend, &i.to_string(), &format!("第 {i} 段会话"));
    }
    app.agent
        .chat
        .push_for_test(EntryKind::User, "修复登录超时");
    app.show_agent_chat_tab();
    app.open_agent_history();
    shoot_if_asked(&mut app, "agent-sessions");
    let picks = |app: &App| -> Vec<usize> {
        (app.agent.view.hits.iter())
            .filter_map(|(_, hit)| match hit {
                super::super::ChatHit::Pick(at) => Some(*at),
                _ => None,
            })
            .collect()
    };
    let last = app.agent.view.menu.as_ref().unwrap().items.len() - 1;
    assert!(!picks(&app).contains(&last), "放不下");
    let up = winit::keyboard::Key::Named(winit::keyboard::NamedKey::ArrowUp);
    app.agent_menu_key(&up);
    app.agent_menu_key(&up);
    assert_eq!(app.agent.view.menu.as_ref().unwrap().cursor, Some(last));
    shoot_if_asked(&mut app, "agent-sessions-end");
    assert!(picks(&app).contains(&last));
    assert!(app.agent.view.picker.scroll.get() > 0.0);
    app.type_into_history(Some("段会话 3"));
    shoot_if_asked(&mut app, "agent-sessions-search");
    assert_eq!(app.agent.view.picker.scroll.get(), 0.0);
    use_file_for_test(None);
}
