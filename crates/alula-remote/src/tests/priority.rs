use super::client::text;
use super::desk::{Desk, command_card, quick, session};
use super::replica::{Replica, items};
use crate::Access;
use std::time::Duration;

#[test]
fn approval_flushes_pending_stream_as_one_append() {
    // Make the normal window longer than the socket timeout so passing never relies on a short sleep.
    let mut timing = quick();
    timing.batch_interval = Duration::from_secs(60);
    let desk = Desk::with(Default::default(), timing);
    desk.change(|fake| {
        fake.sessions = vec![session("s1")];
        fake.talk("s1").say("start");
    });
    let (_, mut client) = desk.pair(Access::Operate);
    client.ok(
        "hello",
        r#"{"protocol":2,"app":"test","capabilities":{"eventBatch":32}}"#,
    );
    let mut app = Replica::default();
    assert!(app.merge(&client.ok("session.open", r#"{"session":"s1"}"#)));

    for _ in 0..20 {
        desk.change(|fake| fake.talk("s1").stream("追加"));
    }
    client.ok("ping", "{}");
    assert!(client.events.is_empty());
    desk.change(|fake| fake.session("s1").cards = vec![command_card("c1", "ls")]);
    let packet = client.next_packet().unwrap();
    let messages = items(&packet, "messages");
    assert_eq!(messages.len(), 2);
    let sessions = messages[0].get("data").unwrap();
    let changed = &items(sessions, "changed")[0];
    assert_eq!(text(&items(changed, "cards")[0], "id"), "c1");
    let data = messages[1].get("data").unwrap();
    let append = items(data, "append");
    assert_eq!(append.len(), 1);
    assert_eq!(text(&append[0], "text"), "追加".repeat(20));
    assert!(app.merge(data));
    assert!(desk.run(move |_, fake| app.matches(fake.talk("s1"))));

    desk.change(|fake| fake.session("s1").cards.clear());
    let gone = client.event("sessions");
    assert!(items(&items(&gone, "changed")[0], "cards").is_empty());
}
