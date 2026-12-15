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
    app.agent.view.menu.as_ref().unwrap().items.clone()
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
