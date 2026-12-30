use super::*;

#[test]
fn full_media_window_does_not_block_controls_on_either_device() {
    use crate::limits::TRANSFER_WINDOW;
    use std::time::Instant;

    let (desk, wall) = desk(vec![here(ID)]);
    let size = TRANSFER_WINDOW + 131_072;
    lock(&wall.0).insert(ID.to_owned(), vec![7; size as usize]);
    let (me, mut first) = desk.pair(Access::Operate);
    let (chain, _) = open(&mut first);
    let (_, mut second) = desk.join(Access::Operate);
    let mut files = Phone::of(desk.port, desk.key, me).dial_files().unwrap();
    let reply = files.ask("media.get", &ask(&chain, "e0", ID, "full"));
    assert_eq!(number(reply.get("data").unwrap(), "bytes"), Some(size));

    // Withhold every acknowledgement. The next frame after the window must be the ping reply.
    let mut have = 0;
    while have < TRANSFER_WINDOW {
        let Got::Bytes(bytes) = files.next().unwrap() else {
            panic!("expected media")
        };
        assert!(bytes.iter().all(|&b| b == 7));
        have += bytes.len() as u64;
    }
    assert_eq!(have, TRANSFER_WINDOW);
    let ping = files.send("ping", "{}");
    let Got::Reply(reply) = files.next().unwrap() else {
        panic!("exceeded window")
    };
    assert_eq!(text(&reply, "id"), ping);

    desk.change(|fake| {
        fake.session("s1").cards = vec![crate::tests::desk::command_card("c1", "ls")]
    });
    for client in [&mut first, &mut second] {
        let update = client.event("sessions");
        assert_eq!(items(&items(&update, "changed")[0], "cards").len(), 1);
    }
    let ready = std::sync::Barrier::new(2);
    let control = |client: &mut Client, op: &str, args: &str| {
        ready.wait();
        let start = Instant::now();
        client.ok(op, args);
        eprintln!(
            "{op} returned in {:?}, {have} bytes unacknowledged",
            start.elapsed()
        );
        let update = client.event("sessions");
        assert!(items(&items(&update, "changed")[0], "cards").is_empty());
    };
    std::thread::scope(|scope| {
        scope.spawn(|| {
            control(
                &mut first,
                "card.answer",
                r#"{"session":"s1","card":"c1","answer":{"decision":"allow"}}"#,
            )
        });
        control(&mut second, "turn.stop", r#"{"session":"s1"}"#);
    });
    files.send_have(have);
    assert_eq!(
        body(&mut files, &mut have, size - TRANSFER_WINDOW),
        vec![7; 131_072]
    );
    assert_eq!(have, size);
}
