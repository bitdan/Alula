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
        r#"{"protocol":3,"app":"test","capabilities":{"eventBatch":32}}"#,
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

const SESSION: &str = r#"{"session":"s1"}"#;
const SEND: &str = r#"{"session":"s1","text":"once","when":"queue"}"#;

#[test]
fn control_burst_preserves_send_order_and_yields_to_reads() {
    let desk = Desk::new();
    desk.change(|fake| fake.sessions = vec![session("s1")]);
    let (_, mut reader) = desk.join(Access::Read);
    let (_, mut writer) = desk.join(Access::Operate);
    desk.run(move |server, fake| {
        reader.send("q", "session.options", SESSION);
        reader.ok("ping", "{}");
        writer.send("send", "message.send", SEND);
        for n in 0..10 {
            writer.send(&format!("stop{n}"), "turn.stop", SESSION);
        }
        writer.ok("ping", "{}");
        for position in 0..12 {
            let req = server.try_recv().unwrap();
            match position {
                0 => assert!(matches!(req.call, crate::Call::Send { .. })),
                4 => assert!(matches!(req.call, crate::Call::Options { .. })),
                _ => assert!(matches!(req.call, crate::Call::Stop { .. })),
            }
            fake.handle(server, req);
        }
        assert!(server.try_recv().is_none());
    });
}

#[test]
fn full_device_reserves_controls_and_rejected_send_can_retry() {
    let desk = Desk::new();
    desk.change(|fake| fake.sessions = vec![session("s1")]);
    let (me, mut client) = desk.join(Access::Operate);
    let (_, mut other) = desk.join(Access::Operate);
    let mut client = desk.run(move |server, fake| {
        for n in 0..28 {
            client.send(&format!("q{n}"), "session.options", SESSION);
        }
        client.send("retry", "message.send", SEND);
        assert_eq!(
            super::client::code(&client.answer("retry").unwrap()),
            "not_possible"
        );
        client.send("stop", "turn.stop", SESSION);
        client.ok("ping", "{}");
        other.send("other", "session.options", SESSION);
        other.ok("ping", "{}");
        let first = server.try_recv().unwrap();
        assert!(matches!(first.call, crate::Call::Stop { .. }));
        fake.handle(server, first);
        while let Some(req) = server.try_recv() {
            fake.handle(server, req);
        }
        assert_eq!(fake.done.len(), 30);
        client.answer("stop").unwrap();
        for n in 0..28 {
            client.answer(&format!("q{n}")).unwrap();
        }
        other.answer("other").unwrap();
        client
    });
    client.send("retry", "message.send", SEND);
    desk.until(|_, fake| fake.done.len() == 31);
    // Lose the reply, then replay the same id on the replacement connection.
    client.drop_line();
    let mut back = desk.back(&me);
    back.send("retry", "message.send", SEND);
    assert_eq!(
        back.answer("retry").unwrap().get("ok"),
        Some(&winc_config::Json::Bool(true))
    );
    assert_eq!(desk.done().len(), 31);
}

#[test]
fn missing_append_reopens_from_last_applied_revision() {
    let desk = Desk::new();
    desk.change(|fake| {
        fake.sessions = vec![session("s1")];
        fake.talk("s1").say("begin");
    });
    let (me, mut client) = desk.join(Access::Read);
    let mut app = Replica::default();
    assert!(app.merge(&client.ok("session.open", SESSION)));
    let saved = app.args("s1");
    desk.change(|fake| fake.talk("s1").stream(" lost"));
    let lost = client.event("entries");
    assert_eq!(items(&lost, "append").len(), 1);
    desk.change(|fake| fake.talk("s1").stream(" later"));
    assert!(!app.merge(&client.event("entries")));
    assert_eq!(app.args("s1"), saved);
    client.drop_line();
    let mut back = desk.back(&me);
    let delta = back.ok("session.open", &saved);
    assert_eq!(
        delta.get("reset").and_then(winc_config::Json::as_bool),
        Some(false)
    );
    assert!(app.merge(&delta));
    assert!(desk.run(move |_, fake| app.matches(fake.talk("s1"))));
}

#[test]
fn reconnect_cannot_bypass_device_limit_or_lose_a_pending_stop() {
    let desk = Desk::new();
    desk.change(|fake| {
        fake.sessions = vec![session("s1")];
        fake.hold = true;
    });
    let (me, mut client) = desk.join(Access::Operate);
    for n in 0..28 {
        client.send(&format!("q{n}"), "session.options", SESSION);
    }
    for n in 0..4 {
        client.send(&format!("stop{n}"), "turn.stop", SESSION);
    }
    desk.until(|_, fake| fake.held.len() == 32);
    client.drop_line();
    let mut back = desk.back(&me);
    assert_eq!(back.err("turn.stop", SESSION), "not_possible");
    back.send("stop0", "turn.stop", SESSION);
    back.ok("ping", "{}");
    desk.run(|server, fake| {
        assert_eq!(fake.held.len(), 32);
        for req in std::mem::take(&mut fake.held) {
            fake.handle(server, req);
        }
    });
    assert_eq!(
        back.answer("stop0").unwrap().get("ok"),
        Some(&winc_config::Json::Bool(true))
    );
    assert_eq!(desk.done().len(), 32);
}
