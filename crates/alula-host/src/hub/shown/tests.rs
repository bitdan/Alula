use alula_agent::chat::Event;

use super::*;

fn said() -> Session {
    let mut session = Session::default();
    session.apply(Event::TurnStarted);
    session
}

fn ids<'a>(sessions: impl Iterator<Item = &'a Session>) -> Vec<u64> {
    sessions.map(|s| s.id).collect()
}

#[test]
fn seats_keep_their_order_and_come_before_the_parked_ones() {
    let mut hub = AgentHub::default();
    let (one, two, parked, next) = (said(), said(), said(), said());
    let [a, b, c, d] = [&one, &two, &parked, &next].map(|s| s.id);
    hub.park(parked);
    let first = hub.seat(one);
    let second = hub.seat(two);
    assert_eq!(ids(hub.shown()), [a, b]);
    assert_eq!(ids(hub.open()), [a, b, c]);
    assert_eq!(hub.open_mut().map(|s| s.id).collect::<Vec<_>>(), [a, b, c]);

    // 第一个窗口换一段看：位置不变。
    let old = hub.reseat(&first, next);
    assert_eq!((old.id, hub.seated(&first).id), (a, d));
    hub.park(old);
    assert_eq!(ids(hub.open()), [d, b, c, a]);

    // 窗口关掉，座位收回，编号不再给别人。
    assert_eq!(hub.unseat(&first).unwrap().id, d);
    assert!(hub.unseat(&first).is_none());
    let third = hub.seat(said());
    assert_ne!(first, third);
    assert_eq!(hub.seated(&second).id, b);
    assert_eq!(hub.shown().count(), 2);
}

#[test]
fn a_seated_session_is_not_taken_as_a_parked_one() {
    let mut hub = AgentHub::default();
    let mut session = said();
    session.dir = "F:/no-such/app".into();
    let (id, dir) = (session.id, session.dir.clone());
    let seat = hub.seat(session);
    assert!(hub.take_id(id).is_none() && hub.take(&dir).is_none());
    assert_eq!(hub.in_dir(&dir).count(), 0);
    assert!(hub.poll(id).is_none(), "由窗口处理");
    assert_eq!(hub.seated(&seat).id, id);
}
