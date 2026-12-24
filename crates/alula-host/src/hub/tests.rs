//! 会话在窗口和进程之间交接。进程那几条用一个假的 `claude`：按固定的时刻送出两轮回答。

use super::*;
use alula_agent::chat::Event;
use std::path::PathBuf;

#[test]
fn a_parked_session_speaks_up_when_it_needs_the_user() {
    let mut hub = AgentHub::default();
    let mut session = Session::default();
    session.dir = PathBuf::from("F:/no-such/app");
    let id = session.id;
    hub.park(Session::default());
    assert!(hub.parked.is_empty(), "空白的不留");
    session.apply(Event::TurnStarted);
    hub.park(session);
    assert_eq!(hub.poll(id), Some(None), "没有新情况");
    assert_eq!(hub.poll(u64::MAX), None, "不在这里");
    assert_eq!(hub.active(), 1);
    assert!(hub.take(Path::new("F:/no-such/other")).is_none());
    assert_eq!(hub.take(Path::new("F:/no-such/app")).unwrap().id, id);
}
