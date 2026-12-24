use super::*;
use alula_agent::chat::{Backend, Event};

#[test]
fn a_sent_question_gets_the_id_of_its_turn() {
    let mut chat = Session {
        backend: Backend::Codex,
        session: Some("one".into()),
        ..Session::default()
    };
    chat.queue_for_test("第一问");
    chat.flow.deliver();
    assert!(chat.send_next(|_, _, _| true));
    // 编号回来以前又追加了一句。
    chat.push(EntryKind::User, "追加");
    chat.apply(Event::TurnId("a".into()));
    let turns: Vec<_> = chat.entries.iter().map(|e| e.turn.as_deref()).collect();
    assert_eq!(turns, [Some("a"), None]);
    // 不是提问开始的一轮没有地方记。
    chat.apply(Event::TurnId("b".into()));
    assert_eq!(chat.turn_entry("b"), None);
}
