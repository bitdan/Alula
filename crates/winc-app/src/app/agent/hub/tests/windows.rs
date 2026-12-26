//! 窗口正在看的会话归哪里、别的窗口拿不拿得到。

use super::*;

/// 两个窗口，各开一个目录、各有一段说过话的会话。
fn two_windows(one: &Path, two: &Path) -> (Winc, [crate::winc::WindowKey; 2], [u64; 2]) {
    let mut winc = Winc::new(None, None);
    let keys = [one, two].map(|dir| winc.add_detached(opened(dir)));
    let ids = keys.map(|key| {
        let app = winc.app(key);
        app.sync_agent_folder();
        app.agent
            .chat
            .get_mut()
            .push_for_test(EntryKind::User, "问过的");
        app.agent.chat.get().id
    });
    (winc, keys, ids)
}

#[test]
fn a_window_cannot_take_the_session_another_one_is_showing() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut winc, [a, b], [in_a, in_b]) = two_windows(one.path(), two.path());

    assert!(!winc.app(b).show_agent_task(in_a));
    let hub = |winc: &mut Winc, id| winc.app(b).link.shared.agents.borrow_mut().take_id(id);
    assert!(hub(&mut winc, in_a).is_none());
    // 打开同一个目录也拿不走，得到的是新的一段。
    winc.app(b).open_folder_now(one.path());
    winc.app(b).sync_agent_folder();
    assert_ne!(winc.app(b).agent.chat.get().id, in_a);
    assert_eq!(winc.app(a).agent.chat.get().id, in_a);
    assert_eq!(winc.app(a).agent.chat.get().entries.len(), 1);

    // 原来看着的停放起来了，哪个窗口都能接。
    assert!(winc.app(a).show_agent_task(in_b));
    assert_eq!(winc.app(a).agent.chat.get().id, in_b);
    assert!(winc.app(b).show_agent_task(in_a));
    assert_eq!(winc.app(b).agent.chat.get().id, in_a);
}

#[test]
fn a_closed_window_parks_what_it_was_showing_once() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut winc, [a, b], ids) = two_windows(one.path(), two.path());
    let rows = |winc: &mut Winc| {
        winc.settle_for_test();
        let hub = winc.app(b).link.shared.agents.borrow();
        let rows = hub.overview().sessions.iter();
        let mut rows: Vec<_> = rows.map(|r| (r.id, r.window.is_some())).collect();
        rows.sort_unstable();
        rows
    };
    assert_eq!(rows(&mut winc), [(ids[0], true), (ids[1], true)]);
    winc.app(a).request_close_window();
    assert_eq!(rows(&mut winc), [(ids[0], false), (ids[1], true)]);
    assert_eq!(winc.keys(), [b]);
}
