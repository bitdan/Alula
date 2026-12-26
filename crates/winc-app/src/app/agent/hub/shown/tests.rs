use super::*;
use crate::app::agent::chat::EntryKind;
use crate::app::snapshot::blank_app;
use crate::winc::Winc;

fn shown(shared: &Rc<Shared>) -> Vec<u64> {
    let hub = shared.agents.borrow();
    hub.shown().map(|s| s.id).collect()
}

#[test]
fn joining_moves_the_session_and_dropping_takes_it_away() {
    let shared = Rc::<Shared>::default();
    let mut view = Shown::default();
    view.get_mut().push_for_test(EntryKind::User, "问过的");
    let (id, own) = (view.get().id, Rc::clone(&view.shared));
    assert_eq!(shown(&own), [id]);

    view.join(&shared);
    assert!(shown(&own).is_empty(), "原来那份里不留");
    assert_eq!(shown(&shared), [id]);
    assert_eq!((view.get().id, view.get().entries.len()), (id, 1));
    // 再接一次还是它。
    view.join(&shared);
    assert_eq!(shown(&shared), [id]);

    let other = Shown::default();
    drop(other);
    assert_eq!(shown(&shared), [id]);
    drop(view);
    assert!(shown(&shared).is_empty());
}

#[test]
fn every_window_has_one_seat_until_it_is_gone() {
    let mut winc = Winc::new(None, None);
    let keys = [(); 3].map(|()| winc.add_detached(blank_app(false)));
    let shared = Rc::clone(&winc.app(keys[0]).link.shared);
    let ids = keys.map(|key| winc.app(key).agent.chat.get().id);
    winc.settle_for_test();
    assert_eq!(shown(&shared), ids);

    // 普通的窗口关掉；设置窗口藏起来以后直接去掉，不走关窗口那一套。
    winc.app(keys[0]).request_close_window();
    winc.app(keys[1]).window.settings_only = true;
    winc.app(keys[1]).window.hidden = true;
    winc.settle_for_test();
    assert_eq!(winc.keys(), [keys[2]]);
    assert_eq!(shown(&shared), [ids[2]]);
    assert_eq!(shared.agents.borrow().parked().count(), 0);

    drop(winc);
    assert!(shown(&shared).is_empty());
}

#[test]
fn a_window_can_go_while_the_core_is_borrowed() {
    let view = Shown::default();
    let shared = Rc::clone(&view.shared);
    let hub = shared.agents.borrow();
    drop(view);
    assert_eq!(hub.shown().count(), 1, "没收成，但也没有 panic");
}
