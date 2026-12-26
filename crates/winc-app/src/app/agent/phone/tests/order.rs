//! 手机列表里各段会话：窗口正在看的和停放着的各列一次，按编号排，窗口换着看时先后不变。

use super::*;

/// 配上一台新的手机，它收到的列表里各段的编号。
fn listed(desk: &mut Desk) -> Vec<String> {
    let (_, _, hello) = desk.pair(Access::Read);
    let sessions = list(&hello, "sessions").iter();
    sessions.map(|s| text(s, "id").to_owned()).collect()
}

#[test]
fn sessions_are_listed_once_in_the_same_order_whichever_window_shows_them() {
    let mut desk = Desk::new(false, &[]);
    let (first, second) = (desk.first, desk.second);
    let app = desk.winc.app(second);
    app.agent
        .chat
        .get_mut()
        .push_for_test(EntryKind::User, "第二个窗口");
    let in_second = app.agent.chat.get().id;
    let parked = ["停放一", "停放二"].map(|said| {
        let mut session = app.agent.chat.get().fresh();
        session.push_for_test(EntryKind::User, said);
        let id = session.id;
        app.link.shared.agents.borrow_mut().park(session);
        id
    });
    let names = |ids: &[u64]| ids.iter().map(|id| format!("s{id}")).collect::<Vec<_>>();
    let shown = desk.id;
    let mut all = names(&[shown, in_second, parked[0], parked[1]]);
    all.sort();
    assert_eq!(listed(&mut desk), all);

    // 第一个窗口换一段看，换下来的停放起来。
    assert!(desk.winc.app(first).show_agent_task(parked[0]));
    assert_eq!(listed(&mut desk), all);
    assert!(desk.winc.app(first).show_agent_task(shown));
}
