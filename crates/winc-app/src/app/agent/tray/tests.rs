use std::path::Path;

use super::*;
use crate::app::agent::hub::tests::{opened, start_two_turns};
use crate::app::snapshot::blank_app;
use crate::app::{Command, SaveChoice};
use crate::winc::{Winc, WindowKey};

/// 只有一个窗口 `app` 的应用，开着手机远程的设置，状态写在 `state` 目录里。
fn alone(mut app: App, state: &Path) -> (Winc, WindowKey) {
    app.store.state_path = Some(state.join("state.json"));
    app.backup.root = Some(state.join("backups"));
    app.config.agent_enabled = Some(true);
    app.config.agent.phone = Some(true);
    let mut winc = Winc::new(None, None);
    let key = winc.add_detached(app);
    winc.app(key).link.shared.agents.borrow_mut().tray.test = Some(TestTray::default());
    (winc, key)
}

fn tray<R>(winc: &mut Winc, key: WindowKey, f: impl FnOnce(&mut Tray) -> R) -> R {
    f(&mut winc.app(key).link.shared.agents.borrow_mut().tray)
}

/// 关掉窗口并处理完，返回应用是不是要退出了。
fn close(winc: &mut Winc, key: WindowKey) -> bool {
    winc.app(key).request_close_window();
    winc.settle_for_test().1
}

#[test]
fn an_unfinished_agent_keeps_running_in_the_tray_and_comes_back_with_its_folder() {
    let (dir, state) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut winc, key) = alone(opened(dir.path()), state.path());
    winc.app(key).config.agent.phone = None;
    start_two_turns(winc.app(key), dir.path());
    let id = winc.app(key).agent.chat.get().id;
    winc.settle_for_test();

    assert!(!close(&mut winc, key));
    assert!(winc.app(key).window.hidden);
    let said = tray(&mut winc, key, |tray| tray.said().to_vec());
    assert_eq!(said, [t!("agent-chat-left", count = 1)], "只说一次");

    // 没有窗口可以提示：由图标说会话有了进展。
    let start = std::time::Instant::now();
    while winc.app(key).link.shared.agents.borrow().active() > 0 {
        assert!(start.elapsed().as_secs() < 30, "没有答完");
        std::thread::sleep(std::time::Duration::from_millis(50));
        winc.agent_session_for_test(id);
    }
    assert!(tray(&mut winc, key, |tray| tray.said().len()) > 1);

    winc.tray_action_for_test(TrayAction::Open);
    winc.settle_for_test();
    let app = winc.app(key);
    assert!(!app.window.hidden);
    assert!(winc_editor::same_folder(
        app.editor.root().unwrap(),
        dir.path()
    ));
    app.sync_agent_folder();
    assert_eq!(app.agent.chat.get().id, id);
    app.stop_agent_session();
    assert!(!tray(&mut winc, key, |tray| tray.shown()));
}

#[test]
fn quitting_from_the_tray_remembers_the_folder_and_unsaved_changes() {
    let (dir, state) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let file = dir.path().join("a.txt");
    std::fs::write(&file, "旧的\n").unwrap();
    let (mut winc, key) = alone(opened(dir.path()), state.path());
    winc.app(key).open_path(&file);
    winc.app(key).run(Command::Insert("没存".into()));
    let folder = winc.app(key).editor.root().unwrap().to_path_buf();

    assert!(!close(&mut winc, key), "开着手机远程，留在托盘");
    assert!(tray(&mut winc, key, |tray| tray.shown()));
    let said = tray(&mut winc, key, |tray| tray.said().to_vec());
    assert_eq!(said, [t!("agent-tray-running")]);

    winc.tray_action_for_test(TrayAction::Open);
    winc.settle_for_test();
    let app = winc.app(key);
    assert!(app.editor.active().unwrap().is_dirty(), "没存的内容还在");

    assert!(!close(&mut winc, key));
    winc.tray_action_for_test(TrayAction::Quit);
    assert!(winc.settle_for_test().1, "退出不会又留在托盘");
    winc.app(key).save_session();
    assert_eq!(winc.app(key).state.last, Some(folder));
}

#[test]
fn tabs_without_a_folder_ask_first_and_come_back() {
    let (dir, state) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut winc, key) = alone(blank_app(false), state.path());
    // 标签记的是真实路径，临时目录可能是短文件名或符号链接。
    let root = winc_config::files::canonicalize(dir.path()).unwrap();
    let files = ["a.txt", "b.txt"].map(|name| root.join(name));
    for file in &files {
        std::fs::write(file, "x\n").unwrap();
        winc.app(key).open_path(file);
    }
    winc.app(key).open_path(&files[0]);
    winc.app(key).new_file();
    winc.app(key).run(Command::Insert("笔记".into()));

    // 未命名的内容没有地方恢复：先问，取消就不关。
    assert!(!close(&mut winc, key));
    assert!(winc.app(key).closing.prompt.is_some() && !winc.app(key).window.hidden);
    winc.app(key).answer_save_prompt(SaveChoice::Cancel);
    winc.settle_for_test();
    assert!(!tray(&mut winc, key, |tray| tray.shown()));

    winc.app(key).request_close_window();
    winc.app(key).answer_save_prompt(SaveChoice::Discard);
    winc.settle_for_test();
    assert!(winc.app(key).window.hidden);
    // 这时退出的话，下次启动恢复它们。
    let kept = winc.app(key).standalone_session(true).unwrap();
    assert_eq!(kept.tabs, files.clone().map(Tab::File));

    winc.tray_action_for_test(TrayAction::Open);
    winc.settle_for_test();
    let paths: Vec<_> = (winc.app(key).editor.documents.iter())
        .filter_map(|doc| doc.path.clone())
        .collect();
    assert_eq!(paths, files);
}

#[test]
fn closing_quits_when_nothing_would_keep_running() {
    let state = tempfile::tempdir().unwrap();
    let quits = |change: fn(&mut App)| {
        let (mut winc, key) = alone(blank_app(false), state.path());
        change(winc.app(key));
        let quits = close(&mut winc, key);
        assert_ne!(quits, winc.app(key).window.hidden);
        quits
    };
    // macOS 上本来就不退出。
    let usual = !cfg!(target_os = "macos");
    assert!(!quits(|_| {}));
    assert_eq!(quits(|app| app.config.agent.phone = None), usual);
    assert_eq!(quits(|app| app.config.agent.tray = Some(false)), usual);
    assert_eq!(quits(|app| app.config.agent_enabled = None), usual);
    assert_eq!(quits(|app| app.store.state_path = None), usual, "临时打开");
    let no_tray = |app: &mut App| app.link.shared.agents.borrow_mut().tray.test = None;
    assert_eq!(quits(no_tray), usual, "没有托盘的平台");
}

#[test]
fn explicit_quits_and_installers_are_not_held_by_the_tray() {
    let state = tempfile::tempdir().unwrap();
    let asks: [fn(&mut App); 3] = [
        App::ask_quit,
        App::request_quit,
        // 安装程序直接发来的关闭。
        |app| app.close_requested_by(false),
    ];
    for ask in asks {
        let (mut winc, key) = alone(blank_app(false), state.path());
        ask(winc.app(key));
        assert!(winc.settle_for_test().1);
    }
    let (mut winc, key) = alone(blank_app(false), state.path());
    winc.app(key).close_requested_by(true);
    assert!(!winc.settle_for_test().1 && winc.app(key).window.hidden);
}

#[test]
fn a_window_that_cannot_get_a_tray_icon_stays_open_and_quits_next_time() {
    let (dir, state) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut winc, key) = alone(opened(dir.path()), state.path());
    tray(&mut winc, key, |tray| {
        tray.test = Some(TestTray { broken: true });
    });
    assert!(!close(&mut winc, key));
    let app = winc.app(key);
    assert!(!app.window.hidden && app.editor.root().is_some());
    if !cfg!(target_os = "macos") {
        assert!(close(&mut winc, key));
    }
}
