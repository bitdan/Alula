//! 经过真实连接的场景：配对、同步、去重、撤销、两台设备。

use winc_config::Json;

use super::client::{Closed, code, text};
use super::desk::{Desk, command_card, entry, session};
use super::replica::{Replica, items};
use crate::limits::*;
use crate::*;

fn with_talk(lines: usize) -> Desk {
    let desk = Desk::new();
    desk.change(move |fake| {
        fake.sessions = vec![session("s1"), session("s2")];
        (0..lines).for_each(|n| fake.talk("s1").say(format!("第 {n} 条")));
    });
    desk
}

/// 收事件，直到副本和电脑上的一样。
fn catch_up(desk: &Desk, client: &mut super::client::Client, app: &mut Replica) -> usize {
    let mut events = 0;
    loop {
        let held = std::mem::take(app);
        let (same, held) = desk.run(move |_, fake| (held.matches(fake.talk("s1")), held));
        *app = held;
        if same {
            return events;
        }
        assert!(app.merge(&client.event("entries")));
        events += 1;
    }
}

const SEND: &str = r#"{"session":"s1","text":"你好","when":"queue"}"#;
const ALLOW: &str = r#"{"session":"s1","card":"c1","answer":{"decision":"allow"}}"#;
const FULL: &str = r#"{"session":"s1","mode":"auto"}"#;

#[test]
fn negotiated_stream_frames_follow_plain_hello() {
    let desk = with_talk(1);
    desk.change(|fake| fake.session("s1").title = "hello".repeat(300));
    let (_, mut client) = desk.pair(Access::Operate);
    let hello = client.ok(
        "hello",
        r#"{"protocol":3,"capabilities":{"protobufAppend":true,"zstd":true}}"#,
    );
    for name in ["protobufAppend", "zstd"] {
        assert_eq!(
            hello.get("capabilities").unwrap().get(name),
            Some(&Json::Bool(true))
        );
    }
    client.ok("session.open", r#"{"session":"s1"}"#);
    desk.change(|fake| fake.talk("s1").stream("追加"));
    let small = client.next_payload().unwrap();
    assert_eq!(&small[..2], &[255, 1]);
    assert!(small.ends_with("追加".as_bytes()));
    desk.change(|fake| fake.talk("s1").stream(&"追加".repeat(300)));
    let large = client.next_payload().unwrap();
    assert_eq!(&large[..2], &[255, 3]);
    let raw = zstd::bulk::decompress(&large[2..], COMPUTER_MESSAGE).unwrap();
    assert!(raw.ends_with("追加".repeat(300).as_bytes()));
}

#[test]
fn batch_limit_is_local_to_each_connection() {
    let desk = with_talk(1);
    let (_, mut client) = desk.pair(Access::Operate);
    let hello = client.ok("hello", r#"{"protocol":3,"app":"test"}"#);
    assert_eq!(
        hello
            .get("capabilities")
            .unwrap()
            .get("eventBatch")
            .unwrap()
            .as_number(),
        Some(1.0)
    );
    client.ok("session.open", r#"{"session":"s1"}"#);
    let (_, mut other) = desk.pair(Access::Operate);
    let agreed = other.ok("hello", r#"{"protocol":3,"capabilities":{"eventBatch":2}}"#);
    assert_eq!(
        agreed
            .get("capabilities")
            .unwrap()
            .get("eventBatch")
            .unwrap()
            .as_number(),
        Some(2.0)
    );
    other.ok("session.open", r#"{"session":"s1"}"#);
    desk.change(|fake| {
        fake.session("s1").title = "updated".to_owned();
        fake.talk("s1").say("start");
    });
    let packet = other.next_packet().unwrap();
    assert_eq!(items(&packet, "messages").len(), 2);
    for name in ["sessions", "entries"] {
        assert_eq!(text(&client.next_packet().unwrap(), "event"), name);
    }
}

#[test]
fn negotiated_batch_combines_session_and_stream_updates() {
    let desk = with_talk(1);
    let (_, mut client) = desk.pair(Access::Operate);
    let hello = client.ok(
        "hello",
        r#"{"protocol":3,"app":"test","capabilities":{"eventBatch":99,"future":true}}"#,
    );
    assert_eq!(
        hello
            .get("capabilities")
            .unwrap()
            .get("eventBatch")
            .unwrap()
            .as_number(),
        Some(32.0)
    );
    let mut app = Replica::default();
    assert!(app.merge(&client.ok("session.open", r#"{"session":"s1"}"#)));
    desk.change(|fake| {
        fake.session("s1").title = "updated".to_owned();
        fake.talk("s1").say("start");
        for _ in 0..20 {
            fake.talk("s1").stream(" more");
        }
    });
    let packet = client.next_packet().unwrap();
    assert_eq!(text(&packet, "t"), "batch");
    let messages = items(&packet, "messages");
    assert_eq!(messages.len(), 2);
    assert_eq!(text(&messages[0], "event"), "sessions");
    assert_eq!(text(&messages[1], "event"), "entries");
    assert!(app.merge(messages[1].get("data").unwrap()));
    assert!(desk.run(move |_, fake| app.matches(fake.talk("s1"))));
    client.ok("ping", "{}");
}

#[test]
fn pair_greet_open_and_follow() {
    let desk = with_talk(3);
    let (_, mut client) = desk.pair(Access::Operate);
    let hello = client.hello();
    assert_eq!(text(&hello, "access"), "operate");
    assert_eq!(text(hello.get("computer").unwrap(), "name"), "TEST-PC");
    assert_eq!(items(&hello, "sessions").len(), 2);

    let mut app = Replica::default();
    assert!(app.merge(&client.ok("session.open", r#"{"session":"s1"}"#)));
    catch_up(&desk, &mut client, &mut app);
    desk.change(|fake| fake.talk("s1").say("正在想"));
    for _ in 0..20 {
        desk.change(|fake| fake.talk("s1").stream("，再想想"));
    }
    catch_up(&desk, &mut client, &mut app);

    // 发消息：答复说明怎么发的，对话里带着同一个编号。
    client.send("my-id", "message.send", SEND);
    let reply = client.answer("my-id").unwrap();
    assert_eq!(text(reply.get("data").unwrap(), "as"), "sent");
    catch_up(&desk, &mut client, &mut app);
    let sent = desk.run(|_, fake| {
        let talk = fake.talk("s1");
        talk.entry(talk.len() - 1).sent.unwrap().into_owned()
    });
    assert_eq!(sent, "my-id");

    // 关上以后不再送；列表的变化还是送。
    client.ok("session.close", r#"{"session":"s1"}"#);
    desk.change(|fake| {
        fake.talk("s1").say("没有人看");
        fake.sessions.pop();
    });
    let gone = client.event("sessions");
    assert_eq!(items(&gone, "removed"), [Json::String("s2".to_owned())]);
    assert!(client.events.is_empty());
    assert_eq!(
        client.err("session.open", r#"{"session":"s2"}"#),
        "not_found"
    );
}

#[test]
fn coming_back_only_fetches_what_changed() {
    let desk = with_talk(200);
    let (me, mut client) = desk.join(Access::Read);
    let mut app = Replica::default();
    app.merge(&client.ok("session.open", r#"{"session":"s1"}"#));
    client.drop_line();

    desk.change(|fake| {
        fake.talk("s1").edit(180, |e| e.text = "改过".into());
        fake.talk("s1").say("断线时说的");
    });
    let mut client = desk.back(&me);
    let opened = client.ok("session.open", &app.args("s1"));
    assert_eq!(opened.get("reset"), Some(&Json::Bool(false)));
    assert_eq!(items(&opened, "entries").len(), 2);
    app.merge(&opened);
    catch_up(&desk, &mut client, &mut app);

    // 电脑上回退了：换了一串，手里的不能用了。
    client.drop_line();
    desk.change(|fake| fake.talk("s1").truncate(100));
    let mut client = desk.back(&me);
    let opened = client.ok("session.open", &app.args("s1"));
    assert_eq!(opened.get("reset"), Some(&Json::Bool(true)));
    app.merge(&opened);
    catch_up(&desk, &mut client, &mut app);
}

#[test]
fn the_whole_text_comes_on_request() {
    let desk = with_talk(0);
    let whole = "全文".repeat(100_000);
    let long = whole.clone();
    desk.change(|fake| fake.talk("s1").say(long));
    let (_, mut client) = desk.join(Access::Read);
    let opened = client.ok("session.open", r#"{"session":"s1"}"#);
    let shown = &items(&opened, "entries")[0];
    assert!(text(shown, "text").len() <= ENTRY_TEXT);
    let chain = text(&opened, "gen");
    let args = format!(r#"{{"session":"s1","gen":"{chain}","entry":"e0"}}"#);
    let full = client.ok("entry.get", &args);
    assert!(text(full.get("entry").unwrap(), "text") == whole);
    let args = r#"{"session":"s1","gen":"old","entry":"e0"}"#;
    assert_eq!(client.err("entry.get", args), "not_found");
}

#[test]
fn offline_batch_is_not_executed_again_after_restart_before_acknowledgement() {
    let desk = with_talk(0);
    desk.change(|fake| fake.session("s1").held = true);
    let storage = desk.storage.clone();
    let (me, mut client) = desk.join(Access::Operate);
    let batch = ["first", "second", "third"].map(|id| {
        let args = format!(r#"{{"session":"s1","text":"{id}","when":"queue"}}"#);
        (id, args)
    });
    for (id, args) in &batch {
        client.send(id, "message.send", args);
    }
    desk.until(|_, fake| fake.done.len() == 3);
    let queued = desk.run(|_, fake| {
        fake.session("s1")
            .queue
            .iter()
            .map(|message| message.text.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(queued, ["first", "second", "third"]);
    client.drop_line();
    desk.stop(Reason::Quit);

    let desk = Desk::with(storage, super::desk::quick());
    desk.change(|fake| fake.sessions = vec![session("s1")]);
    let mut client = desk.dial(&me);
    let greeting = client.hello();
    let accepted = items(&greeting, "accepted");
    assert_eq!(accepted.len(), 3);
    for (id, args) in batch {
        assert!(accepted.iter().any(|item| item.as_str() == Some(id)));
        client.send(id, "message.send", &args);
        let reply = client.answer(id).unwrap();
        assert_eq!(text(reply.get("data").unwrap(), "as"), "held");
    }
    assert!(desk.done().is_empty());
}

#[test]
fn receipts_survive_restart_without_replaying_the_call() {
    let desk = with_talk(1);
    let storage = desk.storage.clone();
    let (me, mut client) = desk.join(Access::Operate);
    client.send("yes", "message.send", SEND);
    let reply = client.answer("yes").unwrap();
    desk.run(|_, fake| fake.refuse = true);
    client.send("no", "message.send", SEND);
    assert_eq!(code(&client.answer("no").unwrap()), "failed");
    desk.run(|_, fake| fake.hold = true);
    client.send("unknown", "message.send", SEND);
    desk.until(|_, fake| fake.held.len() == 1);
    client.drop_line();
    desk.stop(Reason::Quit);

    // The new server does not even have the original session.
    let desk = Desk::with(storage, super::desk::quick());
    let mut client = desk.dial(&me);
    let greeting = client.hello();
    for (field, id) in [("accepted", "yes"), ("rejected", "no")] {
        let list = greeting.get(field).and_then(Json::as_array).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].as_str(), Some(id));
    }
    client.send("yes", "message.send", SEND);
    assert_eq!(client.answer("yes").unwrap(), reply);
    for (id, expected) in [("no", "failed"), ("unknown", "already_handled")] {
        client.send(id, "message.send", SEND);
        assert_eq!(code(&client.answer(id).unwrap()), expected);
    }
    assert!(desk.done().is_empty());

    let (_, mut second) = desk.pair(Access::Operate);
    assert!(second.hello().get("accepted").is_none());
    desk.change(|fake| fake.sessions = vec![session("s1")]);
    second.send("yes", "message.send", SEND);
    assert_eq!(
        second.answer("yes").unwrap().get("ok"),
        Some(&Json::Bool(true))
    );
    assert_eq!(desk.done().len(), 1);
}

#[test]
fn a_failed_receipt_update_keeps_the_reservation_across_restart() {
    let desk = with_talk(1);
    let storage = desk.storage.clone();
    let (me, mut client) = desk.join(Access::Operate);
    desk.run(|_, fake| fake.hold = true);
    client.send("once", "message.send", SEND);
    desk.until(|_, fake| fake.held.len() == 1);
    *crate::hub::lock(&storage.broken) = true;
    desk.run(|server, fake| {
        let request = fake.held.pop().unwrap();
        fake.handle(server, request);
    });
    assert_eq!(
        client.answer("once").unwrap().get("ok"),
        Some(&Json::Bool(true))
    );
    client.drop_line();
    desk.stop(Reason::Quit);
    *crate::hub::lock(&storage.broken) = false;
    let desk = Desk::with(storage, super::desk::quick());
    let mut client = desk.back(&me);
    client.send("once", "message.send", SEND);
    assert_eq!(code(&client.answer("once").unwrap()), "already_handled");
    assert!(desk.done().is_empty());
}

#[test]
fn a_failed_reservation_does_not_execute() {
    let desk = with_talk(1);
    let (_, mut client) = desk.join(Access::Operate);
    *crate::hub::lock(&desk.storage.broken) = true;
    assert_eq!(client.err("message.send", SEND), "failed");
    assert!(desk.done().is_empty());
}

#[test]
fn the_same_id_runs_once() {
    let desk = with_talk(1);
    let (me, mut client) = desk.join(Access::Operate);
    client.send("once", "message.send", SEND);
    let first = client.answer("once").unwrap();
    client.send("once", "message.send", SEND);
    assert_eq!(client.answer("once").unwrap(), first);

    // 还没做完就断了，重连后用原来的编号再发：等它做完，只做一次。
    desk.run(|_, fake| fake.hold = true);
    client.send("slow", "message.send", SEND);
    desk.until(|_, fake| fake.held.len() == 1);
    client.drop_line();
    let mut client = desk.back(&me);
    client.send("slow", "message.send", SEND);
    // 后发的先答复了，说明上一条已经收到、在等。
    client.ok("ping", "{}");
    desk.run(|server, fake| {
        assert_eq!(fake.held.len(), 1);
        let request = fake.held.pop().unwrap();
        fake.handle(server, request);
    });
    assert_eq!(
        client.answer("slow").unwrap().get("ok"),
        Some(&Json::Bool(true))
    );
    assert_eq!(desk.done().len(), 2);

    // 没有执行的不记：权限改了以后，同一个编号能再试。
    let device = desk.run(|server, _| server.devices()[0].id.clone());
    let (id, back) = (device.clone(), device);
    desk.run(move |server, _| server.set_access(&id, Access::Read).unwrap());
    client.send("later", "message.send", SEND);
    assert_eq!(code(&client.answer("later").unwrap()), "forbidden");
    desk.run(move |server, fake| {
        fake.hold = false;
        server.set_access(&back, Access::Operate).unwrap();
    });
    client.send("later", "message.send", SEND);
    let reply = client.answer("later").unwrap();
    assert_eq!(reply.get("ok"), Some(&Json::Bool(true)));
}

#[test]
fn a_held_message_waits_until_it_is_released_once() {
    let desk = with_talk(0);
    desk.change(|fake| {
        let one = fake.session("s1");
        one.held = true;
        one.queue = vec![Queued {
            text: "先排的".to_owned(),
            sent: None,
            images: 0,
        }];
    });
    let (_, mut client) = desk.pair(Access::Operate);
    let hello = client.hello();
    let held = |one: &Json| one.get("held").and_then(Json::as_bool);
    assert_eq!(held(&items(&hello, "sessions")[0]), Some(true));
    assert_eq!(held(&items(&hello, "sessions")[1]), Some(false));

    let sent = client.ok("message.send", SEND);
    assert_eq!(text(&sent, "as"), "held");
    let changed = client.event("sessions");
    assert_eq!(items(&items(&changed, "changed")[0], "queue").len(), 2);

    // 同一个编号重发，只放行一次，答复也一样。
    const NEXT: &str = r#"{"session":"s1"}"#;
    client.send("go", "queue.next", NEXT);
    let first = client.answer("go").unwrap();
    assert_eq!(first.get("ok"), Some(&Json::Bool(true)));
    client.send("go", "queue.next", NEXT);
    assert_eq!(client.answer("go").unwrap(), first);
    let changed = client.event("sessions");
    let one = &items(&changed, "changed")[0];
    assert_eq!(held(one), Some(true));
    assert_eq!(items(one, "queue").len(), 1);
    assert_eq!(desk.run(|_, fake| fake.talk("s1").len()), 1);

    // 新的请求放行下一条，也就是最后一条。
    client.ok("queue.next", NEXT);
    let changed = client.event("sessions");
    let one = &items(&changed, "changed")[0];
    assert_eq!(held(one), Some(false));
    assert!(items(one, "queue").is_empty());
    assert_eq!(desk.run(|_, fake| fake.talk("s1").len()), 2);

    // 再来一次：已经没有停着的了。
    assert_eq!(client.err("queue.next", NEXT), "not_possible");
}

#[test]
fn two_devices_answer_one_card() {
    let desk = with_talk(1);
    desk.change(|fake| fake.session("s1").cards = vec![command_card("c1", "cargo test")]);
    let (_, mut a) = desk.join(Access::Operate);
    let (_, mut b) = desk.join(Access::Operate);
    // 两边都看着卡片时答，都交到了界面线程。
    desk.run(|_, fake| fake.hold = true);
    a.send("a", "card.answer", ALLOW);
    b.send("b", "card.answer", ALLOW);
    desk.until(|_, fake| fake.held.len() == 2);
    desk.run(|server, fake| {
        fake.hold = false;
        for request in std::mem::take(&mut fake.held) {
            fake.handle(server, request);
        }
    });
    let replies = [a.answer("a").unwrap(), b.answer("b").unwrap()];
    let won = replies
        .iter()
        .filter(|r| r.get("ok") == Some(&Json::Bool(true)));
    assert_eq!(won.count(), 1);
    let lost = replies.iter().find(|r| r.get("error").is_some()).unwrap();
    assert_eq!(code(lost), "already_handled");
    // 两边都看到卡片没了。
    for client in [&mut a, &mut b] {
        let changed = client.event("sessions");
        assert!(items(&items(&changed, "changed")[0], "cards").is_empty());
    }
    // 之后再答，不用问界面线程也知道没了。
    assert_eq!(a.err("card.answer", ALLOW), "already_handled");
}

#[test]
fn revoking_cuts_the_device_off() {
    let desk = with_talk(1);
    let (me, mut client) = desk.join(Access::FullAuto);
    let (_, mut other) = desk.join(Access::FullAuto);
    client.ok("mode.set", FULL);
    client.ok("session.open", r#"{"session":"s1"}"#);
    // 交给了界面线程、还没答复的，撤销以后再答复也没关系。
    desk.run(|_, fake| fake.hold = true);
    client.send("late", "mode.set", r#"{"session":"s2","mode":"auto"}"#);
    desk.until(|_, fake| fake.held.len() == 1);

    desk.run(|server, fake| {
        let id = server.devices()[0].id.clone();
        server.revoke(&id).unwrap();
        // 撤销以后的变化不能送给它。
        fake.talk("s1").say("秘密");
        fake.publish(server);
        let request = fake.held.pop().unwrap();
        fake.hold = false;
        server.reply(request.key, Ok(Reply::Mode("auto".to_owned())));
    });
    let mut entries = Vec::new();
    let reason = loop {
        match client.next() {
            Ok(message) if text(&message, "event") == "bye" => {
                break text(message.get("data").unwrap(), "reason").to_owned();
            }
            Ok(message) => entries.push(format!("{message:?}")),
            Err(Closed) => panic!("没说原因"),
        }
    };
    assert_eq!(reason, "revoked");
    assert_eq!(client.next(), Err(Closed));
    assert!(entries.iter().all(|e| !e.contains("秘密")));

    // 重新连上也什么都没有；别的设备不受影响。
    let mut client = desk.dial(&me);
    assert_eq!(client.err("hello", r#"{"protocol":3}"#), "not_paired");
    assert_eq!(client.next(), Err(Closed));
    other.ok("ping", "{}");
    assert_eq!(desk.run(|server, _| server.devices().len()), 1);
}

#[test]
fn requests_waiting_when_access_is_taken_away_never_reach_the_computer() {
    let desk = with_talk(1);
    let (_, mut client) = desk.join(Access::Operate);
    // 界面线程忙的时候发来的，等它忙完时权限已经改了。
    let (busy, free) = std::sync::mpsc::channel::<()>();
    let (started, start) = std::sync::mpsc::channel::<()>();
    std::thread::scope(|scope| {
        let desk = &desk;
        scope.spawn(move || {
            desk.run(move |server, _| {
                started.send(()).unwrap();
                free.recv().unwrap();
                let id = server.devices()[0].id.clone();
                server.set_access(&id, Access::Read).unwrap();
            });
        });
        start.recv().unwrap();
        client.send("q", "message.send", SEND);
        // 连接线程按先后处理，这条有了答复，上一条就已经排上了。
        client.ok("ping", "{}");
        busy.send(()).unwrap();
    });
    assert_eq!(code(&client.answer("q").unwrap()), "forbidden");
    assert!(desk.done().is_empty());
    assert_eq!(text(&client.event("access"), "access"), "read");
}

#[test]
fn access_decides_what_a_device_can_do() {
    let desk = with_talk(1);
    desk.change(|fake| fake.session("s1").cards = vec![command_card("c1", "ls")]);
    let (_, mut reader) = desk.join(Access::Read);
    reader.ok("session.open", r#"{"session":"s1"}"#);
    reader.ok("session.seen", r#"{"session":"s1"}"#);
    for (op, args) in [
        ("message.send", SEND),
        ("turn.stop", r#"{"session":"s1"}"#),
        ("queue.next", r#"{"session":"s1"}"#),
        ("card.answer", ALLOW),
        ("mode.set", r#"{"session":"s1","mode":"default"}"#),
        ("mode.set", FULL),
    ] {
        assert_eq!(reader.err(op, args), "forbidden", "{op}");
    }
    let (_, mut client) = desk.join(Access::Operate);
    client.ok("mode.set", r#"{"session":"s1","mode":"default"}"#);
    assert_eq!(client.err("mode.set", FULL), "forbidden");
    for action in ["prepare", "restart"] {
        let args = format!(r#"{{"action":"{action}","target":"0.4.1"}}"#);
        assert_eq!(client.err("desktop.update", &args), "forbidden");
        assert_eq!(reader.err("desktop.update", &args), "forbidden");
    }
    let nowhere = r#"{"session":"s1","mode":"nowhere"}"#;
    assert_eq!(client.err("mode.set", nowhere), "bad_request");
    assert_eq!(client.err("turn.stop", r#"{"session":"s9"}"#), "not_found");
    assert_eq!(client.err("turn.stop", "{}"), "bad_request");
    assert_eq!(client.err("future.op", "{}"), "unknown_op");
    client.ok("ping", "{}");
}

#[test]
fn a_new_connection_takes_over() {
    let desk = with_talk(1);
    let (me, mut old) = desk.join(Access::Read);
    // 只是握手，还没证明自己，不顶掉旧的。
    let mut new = desk.dial(&me);
    old.ok("ping", "{}");
    new.hello();
    assert_eq!(old.bye(), "replaced");
    new.ok("ping", "{}");
    assert!(desk.run(|server, _| server.devices()[0].online));
    new.drop_line();
    desk.until(|server, _| !server.devices()[0].online);
}

#[test]
fn muting_is_for_one_device_and_survives_a_restart() {
    let desk = with_talk(1);
    desk.change(|fake| fake.session("s1").record = None);
    let (me, mut client) = desk.join(Access::Read);
    let (_, mut other) = desk.join(Access::Read);
    client.ok("session.mute", r#"{"session":"s1","muted":true}"#);
    // 会话有了记录，静音跟着记录走。
    desk.change(|fake| fake.session("s1").record = Some("claude:new".to_owned()));
    let muted = |hello: &Json| {
        let all = items(hello, "sessions").iter();
        let mut one = all.filter(|s| text(s, "id") == "s1");
        one.next().unwrap().get("muted").unwrap().as_bool().unwrap()
    };
    assert!(muted(&client.hello()));
    assert!(!muted(&other.hello()));

    client.ok("session.mute", r#"{"session":"s1","muted":true}"#);
    let storage = desk.storage.clone();
    desk.stop(Reason::Quit);
    assert_eq!(client.bye(), "quit");
    let desk = Desk::with(storage, super::desk::quick());
    desk.change(|fake| {
        let mut again = session("s1");
        again.record = Some("claude:new".to_owned());
        fake.sessions = vec![again];
    });
    // 私钥和设备都还在，不用重新配对。
    assert!(muted(&desk.dial(&me).hello()));
}

#[test]
fn a_slow_device_does_not_hold_anything_up() {
    let desk = with_talk(0);
    desk.change(|fake| (0..40).for_each(|_| fake.talk("s1").say("")));
    let (_, mut slow) = desk.join(Access::Read);
    let (_, mut fast) = desk.join(Access::Read);
    let mut apps = [Replica::default(), Replica::default()];
    apps[0].merge(&slow.ok("session.open", r#"{"session":"s1"}"#));
    apps[1].merge(&fast.ok("session.open", r#"{"session":"s1"}"#));

    // 每一轮都换掉约 1 MiB。慢的那台一直不收，快的每一轮都收全了才换下一轮。
    const ROUNDS: usize = 40;
    for round in 0..ROUNDS {
        desk.change(move |fake| {
            for at in 0..40 {
                let text = format!("{round:02}").repeat(12_000);
                fake.talk("s1").edit(at, |e| e.text = text.into());
            }
        });
        catch_up(&desk, &mut fast, &mut apps[1]);
    }
    // 中间的那些合并掉了，没有替它攒着：只有系统缓冲区里的和最后的样子。
    let events = catch_up(&desk, &mut slow, &mut apps[0]);
    assert!(events < ROUNDS / 2, "攒了 {events} 条");
}

/// 以前一直等着「能写」，Windows 上每个连接都占满一个核。
#[test]
fn a_connection_with_nothing_to_do_rests() {
    let desk = with_talk(1);
    let (_, mut client) = desk.join(Access::Read);
    client.ok("session.open", r#"{"session":"s1"}"#);
    client.ok("ping", "{}");
    let waits = |desk: &Desk| desk.run(|server, _| server.waits());
    let before = waits(&desk);
    std::thread::sleep(std::time::Duration::from_millis(300));
    let more = waits(&desk) - before;
    assert!(more < 20, "没事做时醒了 {more} 次");
    client.ok("ping", "{}");
}

#[test]
fn a_huge_session_list_arrives_in_pieces() {
    let desk = Desk::new();
    desk.change(|fake| {
        for n in 0..8 {
            let mut one = session(&format!("s{n}"));
            one.cards = vec![command_card(&format!("c{n}"), "x".repeat(900_000))];
            fake.sessions.push(one);
        }
        let mut large = session("large");
        large.cards = vec![command_card("big", "x".repeat(CARDS))];
        fake.sessions.push(large);
    });
    let (_, mut client) = desk.pair(Access::Operate);
    // 每条消息不超过上限由客户端核对。
    let hello = client.hello();
    let mut cards = std::collections::BTreeMap::new();
    let mut take = |sessions: &[Json]| {
        for one in sessions {
            let kinds = items(one, "cards")
                .iter()
                .map(|c| text(c, "kind").to_owned());
            cards.insert(text(one, "id").to_owned(), kinds.collect::<Vec<_>>());
        }
        cards.values().all(|kinds| !kinds.is_empty())
    };
    assert_eq!(items(&hello, "sessions").len(), 9, "列表是全的");
    let mut whole = take(items(&hello, "sessions"));
    assert!(!whole);
    while !whole {
        whole = take(items(&client.event("sessions"), "changed"));
    }
    assert_eq!(cards["large"], ["computer"]);
    assert_eq!(cards["s7"], ["command"]);
    let args = r#"{"session":"large","card":"big","answer":{"decision":"allow"}}"#;
    assert_eq!(client.err("card.answer", args), "needs_computer");
}

#[test]
fn answers_must_fit_the_card() {
    let desk = with_talk(1);
    let question = |multi, other| Question {
        header: "范围".to_owned(),
        question: "改哪些？".to_owned(),
        options: ["甲", "乙"]
            .map(|label| QuestionOption {
                label: label.to_owned(),
                description: String::new(),
            })
            .into(),
        multi,
        other,
    };
    let card = move |id: &str, what, decisions| Card {
        id: id.to_owned(),
        what,
        decisions,
        remember: None,
    };
    let questions = vec![question(true, false), question(false, true)];
    desk.change(move |fake| {
        let plan = CardKind::Plan {
            text: "计划".to_owned(),
        };
        let kinds = vec![Decision::Allow, Decision::Deny];
        fake.session("s1").cards = vec![
            command_card("command", "ls"),
            card("plan", plan, kinds),
            card("ask", CardKind::Question { questions }, Vec::new()),
        ];
    });
    let (_, mut client) = desk.join(Access::Operate);
    let mut check = |card: &str, answer: &str| {
        let args = format!(r#"{{"session":"s1","card":"{card}","answer":{answer}}}"#);
        client.ask("card.answer", &args).unwrap()
    };
    for (card, answer) in [
        ("command", r#"{"decision":"cancel"}"#),
        ("command", r#"{"decision":"whatever"}"#),
        ("command", r#"{"decision":"deny","feedback":"为什么"}"#),
        ("command", r#"{"skip":true}"#),
        ("plan", r#"{"decision":"allow","feedback":"好"}"#),
        ("ask", r#"{"decision":"allow"}"#),
        ("ask", r#"{"skip":false}"#),
        ("ask", r#"{"answers":[{"options":[0]}]}"#),
        ("ask", r#"{"answers":[{"options":[0,0]},{"options":[0]}]}"#),
        ("ask", r#"{"answers":[{"options":[2]},{"options":[0]}]}"#),
        ("ask", r#"{"answers":[{"options":[-1]},{"options":[0]}]}"#),
        ("ask", r#"{"answers":[{"options":[0]},{"options":[0,1]}]}"#),
        (
            "ask",
            r#"{"answers":[{"options":[],"text":"丙"},{"options":[0]}]}"#,
        ),
        ("ask", r#"{"answers":[{"options":[0]},{"options":[]}]}"#),
        (
            "ask",
            r#"{"answers":[{"options":[0]},{"options":[0],"text":"丙"}]}"#,
        ),
    ] {
        assert_eq!(code(&check(card, answer)), "bad_request", "{card} {answer}");
    }
    for (card, answer) in [
        ("command", r#"{"decision":"deny"}"#),
        ("plan", r#"{"decision":"deny","feedback":"先别动数据库"}"#),
        (
            "ask",
            r#"{"answers":[{"options":[0,1]},{"options":[],"text":"丙"}]}"#,
        ),
    ] {
        let reply = check(card, answer);
        assert_eq!(reply.get("ok"), Some(&Json::Bool(true)), "{card} {answer}");
    }
}

#[test]
fn closing_while_opening_stops_the_updates() {
    let desk = with_talk(1);
    let (_, mut client) = desk.join(Access::Read);
    let (free, busy) = std::sync::mpsc::channel::<()>();
    let (started, start) = std::sync::mpsc::channel::<()>();
    std::thread::scope(|scope| {
        let desk = &desk;
        scope.spawn(move || {
            desk.run(move |_, _| {
                started.send(()).unwrap();
                busy.recv().unwrap();
            });
        });
        start.recv().unwrap();
        client.send("open", "session.open", r#"{"session":"s1"}"#);
        client.ok("session.close", r#"{"session":"s1"}"#);
        free.send(()).unwrap();
    });
    client.answer("open").unwrap();
    desk.change(|fake| {
        fake.talk("s1").push(entry(EntryKind::Note, "没有人看"));
        fake.session("s1").title = "改了".to_owned();
    });
    client.event("sessions");
    client.ok("ping", "{}");
    assert!(client.events.is_empty());
}

#[test]
fn devices_hear_whether_someone_is_at_the_computer() {
    let desk = with_talk(0);
    desk.run(|server, _| server.set_present(true));
    let (_, mut client) = desk.pair(Access::Read);
    let present = |json: &Json| json.get("present").and_then(Json::as_bool);
    assert_eq!(present(&client.hello()), Some(true));
    // 没变的不说。
    desk.run(|server, _| server.set_present(true));
    desk.run(|server, _| server.set_present(false));
    assert_eq!(present(&client.event("present")), Some(false));
    desk.run(|server, _| server.set_present(true));
    assert_eq!(present(&client.event("present")), Some(true));
}

#[test]
fn devices_hear_where_the_computer_can_be_reached() {
    let desk = with_talk(0);
    let (_, mut client) = desk.pair(Access::Read);
    let addresses = |json: &Json| -> Vec<String> {
        let list = items(json, "addresses").iter();
        list.filter_map(Json::as_str).map(str::to_owned).collect()
    };
    // 不知道时不写这一项：空的会被当成一个地址也没有。
    assert_eq!(client.hello().get("addresses"), None);
    let set = |list: &[&str]| {
        let list: Vec<String> = list.iter().map(|&a| a.to_owned()).collect();
        desk.run(move |server, _| server.set_addresses(list.clone()));
    };
    let both = ["192.168.1.20:27866", "[fd00::5]:27866"];
    set(&both);
    assert_eq!(addresses(&client.event("addresses")), both);
    // 没变的和空的不说：下一个事件是后来换的。
    set(&both);
    set(&[]);
    assert_eq!(addresses(&client.hello()), both);
    let many: Vec<String> = (1..=9).map(|n| format!("10.0.0.{n}:27866")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    set(&many);
    assert_eq!(addresses(&client.event("addresses")), many[..8]);
}

#[test]
fn a_new_session_is_started_once_and_can_be_opened_right_away() {
    let desk = Desk::new();
    let (_, mut client) = desk.join(Access::Operate);
    let options = client.ok("start.options", "{}");
    assert_eq!(text(&options, "agent"), "claude");
    let args = r#"{"project":"p","agent":"claude","text":"新的问题"}"#;
    let id = client.id();
    // 没收到答复时会用原来的编号重发：只建一段。
    for _ in 0..2 {
        client.send(&id, "session.start", args);
        let reply = client.answer(&id).unwrap();
        assert_eq!(text(reply.get("data").unwrap(), "session"), "new");
    }
    let open = client.ok("session.open", r#"{"session":"new"}"#);
    assert_eq!(text(&items(&open, "entries")[0], "sent"), id);
    let done = desk.done();
    let started = done
        .iter()
        .filter(|call| call.starts_with("Start {"))
        .count();
    assert_eq!(started, 1, "{done:?}");
    assert!(!done.concat().contains("新的问题"), "日志里没有内容");
}

#[test]
fn forking_names_an_entry_that_is_still_there() {
    let desk = Desk::new();
    desk.change(|app| app.sessions = vec![session("s1")]);
    desk.change(|app| app.talk("s1").say("好了"));
    let (_, mut viewer) = desk.join(Access::Read);
    let (_, mut client) = desk.join(Access::Operate);
    let chain = |client: &mut super::client::Client| {
        text(&client.ok("session.open", r#"{"session":"s1"}"#), "gen").to_owned()
    };
    let args = |chain: &str, entry: &str| {
        format!(r#"{{"session":"s1","gen":"{chain}","entry":"{entry}"}}"#)
    };
    let now = chain(&mut viewer);
    assert_eq!(viewer.err("session.fork", &args(&now, "e0")), "forbidden");
    let now = chain(&mut client);
    let forked = client.ok("session.fork", &args(&now, "e0"));
    assert_eq!(text(&forked, "session"), "fork0");
    for (chain, entry) in [("old", "e0"), (now.as_str(), "e9")] {
        assert_eq!(client.err("session.fork", &args(chain, entry)), "not_found");
    }
    desk.change(|app| app.sessions[0].fork = Fork::No);
    assert_eq!(
        client.err("session.fork", &args(&now, "e0")),
        "not_possible"
    );
}

#[test]
fn sessions_are_managed_only_as_far_as_they_can_be() {
    let desk = Desk::new();
    desk.change(|app| app.sessions = vec![session("s1")]);
    let (_, mut viewer) = desk.join(Access::Read);
    let (_, mut client) = desk.join(Access::Operate);
    let requests = [
        ("session.fork", r#"{"session":"s1"}"#),
        ("session.pin", r#"{"session":"s1","pinned":true}"#),
        ("session.rename", r#"{"session":"s1","name":""}"#),
        (
            "session.delete",
            r#"{"session":"s1","forever":false,"warned":false}"#,
        ),
        ("archive.restore", r#"{"record":"claude:1"}"#),
        ("archive.delete", r#"{"record":"claude:1","forever":false}"#),
    ];
    for (op, args) in requests {
        assert_eq!(viewer.err(op, args), "forbidden", "{op}");
        client.ok(op, args);
    }
    viewer.ok("archive.list", "{}");
    viewer.ok("archive.preview", r#"{"record":"claude:1"}"#);
    viewer.ok("quota.get", "{}");
    // 会话的 `can` 里没有的。
    for (op, args) in [
        ("session.unread", r#"{"session":"s1","unread":true}"#),
        ("session.archive", r#"{"session":"s1","warned":false}"#),
        (
            "session.delete",
            r#"{"session":"s1","forever":true,"warned":false}"#,
        ),
    ] {
        assert_eq!(client.err(op, args), "not_possible", "{op}");
    }
    desk.change(|app| app.sessions[0].can.clear());
    assert_eq!(client.err(requests[0].0, requests[0].1), "not_possible");
    let gone = r#"{"session":"s9","pinned":true}"#;
    assert_eq!(client.err("session.pin", gone), "not_found");
}

#[test]
fn progress_goes_only_to_those_who_look_and_ask_for_it() {
    let desk = with_talk(1);
    let task = |state, stopping| Progress {
        tasks: vec![Task {
            id: "1".to_owned(),
            title: "npm run dev".to_owned(),
            state,
            span: Span {
                since: 5,
                took: None,
            },
            exit: None,
            error: None,
            stopping,
            stop_error: None,
        }],
        ..Progress::default()
    };
    let show = |now: Progress| desk.change(move |fake| _ = fake.progress.insert("s1".into(), now));
    show(task(TaskState::Running, false));
    let (_, mut client) = desk.join(Access::Operate);
    let (_, mut old) = desk.join(Access::Read);
    let first = |json: &Json| items(json, "tasks")[0].clone();

    // 打开以后先送一次；没要的不送。
    old.ok("session.open", r#"{"session":"s1"}"#);
    client.ok("session.open", r#"{"session":"s1","progress":true}"#);
    assert_eq!(text(&first(&client.event("progress")), "state"), "running");
    // 没有变化的不送，变了才送。
    desk.change(|_| ());
    desk.change(|fake| fake.session("s1").title = "改了名".to_owned());
    client.event("sessions");
    // 现在就取：和后面那次改名挨得近时会合成一个。
    old.event("sessions");
    show(task(TaskState::Running, true));
    let now = client.event("progress");
    assert_eq!(first(&now).get("stopping"), Some(&Json::Bool(true)));
    assert!(client.events.is_empty(), "没有多送");

    // 再打开一次重新送；关上以后不送。
    client.ok("session.open", r#"{"session":"s1","progress":true}"#);
    client.event("progress");
    client.ok("session.close", r#"{"session":"s1"}"#);
    show(Progress::default());
    desk.change(|fake| fake.session("s1").title = "又改了名".to_owned());
    client.event("sessions");
    old.event("sessions");
    for one in [&client, &old] {
        assert!((one.events.iter()).all(|e| text(e, "event") != "progress"));
    }
    // 什么都没有也说一声：设备手里的可能是以前的。
    client.ok("session.open", r#"{"session":"s1","progress":true}"#);
    assert!(items(&client.event("progress"), "tasks").is_empty());
}

#[test]
fn a_background_task_is_read_by_all_and_stopped_only_with_enough_access() {
    let desk = with_talk(1);
    let (_, mut viewer) = desk.join(Access::Read);
    let (_, mut client) = desk.join(Access::Operate);
    let one = r#"{"session":"s1","task":"1"}"#;
    let output = viewer.ok("task.output", one);
    let shown = text(&output, "output");
    assert!(shown.len() <= TASK_OUTPUT && shown.starts_with("line\n"));
    assert_eq!(output.get("cut"), Some(&Json::Bool(true)));
    // 手里的还是最新的：不再送一遍。
    let mark = text(&output, "mark");
    let again = format!(r#"{{"session":"s1","task":"1","mark":"{mark}"}}"#);
    let again = viewer.ok("task.output", &again);
    assert_eq!(again.get("same"), Some(&Json::Bool(true)));
    assert_eq!(again.get("output"), None);

    assert_eq!(viewer.err("task.stop", one), "forbidden");
    client.ok("task.stop", one);
    let pulls = viewer.ok("pull.list", r#"{"session":"s1"}"#);
    assert_eq!(items(&pulls, "pulls").len(), PULLS);
    assert_eq!(pulls.get("more"), Some(&Json::Bool(true)));
    let gone = r#"{"session":"s9","task":"1"}"#;
    for op in ["task.output", "task.stop", "pull.list"] {
        assert_eq!(client.err(op, gone), "not_found", "{op}");
    }
}

#[test]
fn finishing_needs_enough_access_and_happens_once() {
    let desk = with_talk(3);
    let (_, mut viewer) = desk.join(Access::Read);
    let (_, mut client) = desk.join(Access::Operate);
    let opened = client.ok("session.open", r#"{"session":"s1"}"#);
    let chain = text(&opened, "gen").to_owned();
    let revert = format!(r#"{{"session":"s1","gen":"{chain}","entry":"e1"}}"#);
    let order = r#""title":"t","body":"b","base":"main","draft":true"#;
    let requests = [
        ("pull.ready", r#"{"session":"s1"}"#.to_owned()),
        ("pull.write", r#"{"session":"s1","mark":"m"}"#.to_owned()),
        (
            "pull.create",
            format!(r#"{{"session":"s1","mark":"m",{order}}}"#),
        ),
        ("session.revert", revert.clone()),
        ("tree.check", r#"{"session":"s1"}"#.to_owned()),
        (
            "tree.remove",
            r#"{"session":"s1","mark":"m","delete_branch":false}"#.to_owned(),
        ),
    ];
    // 会话的 `can` 里没有的；权限先看，权限不够的试不出别的。
    for (op, args) in &requests {
        assert_eq!(viewer.err(op, args), "forbidden", "{op}");
        assert_eq!(client.err(op, args), "not_possible", "{op}");
    }
    desk.change(|app| {
        let all = [Can::OpenPull, Can::Revert, Can::RemoveTree];
        app.session("s1").can.extend(all);
    });
    let look = r#"{"session":"s1","url":"https://github.com/me/app/pull/1"}"#;
    let hand = r#"{"session":"s1","mark":"m","what":"checks"}"#;
    let give = r#"{"session":"s1","hand":"h"}"#;
    viewer.ok("pull.checks", look);
    assert_eq!(viewer.err("pull.hand", hand), "forbidden");
    assert_eq!(viewer.err("pull.send", give), "forbidden");
    client.ok("pull.hand", hand);

    // 要改东西的重发时不再做一遍；只看的每次都看。
    let count = |desk: &Desk, name: &str| {
        let done = desk.done();
        done.iter().filter(|one| one.contains(name)).count()
    };
    for (op, args, name) in [
        ("pull.create", requests[2].1.as_str(), "CreatePull"),
        ("pull.send", give, "SendHand"),
        ("session.revert", revert.as_str(), "Revert"),
        ("tree.remove", requests[5].1.as_str(), "RemoveTree"),
    ] {
        let id = client.id();
        client.send(&id, op, args);
        let first = client.answer(&id).unwrap();
        client.send(&id, op, args);
        assert_eq!(client.answer(&id).unwrap(), first, "{op}");
        assert_eq!(count(&desk, name), 1, "{op}");
        // 退过以后那一条不在了。
        if op == "session.revert" {
            let data = first.get("data").unwrap();
            assert_eq!(text(data, "question"), "第 1 条");
            assert_eq!(client.err(op, args), "not_found");
        }
    }
    assert_eq!(client.err("pull.ready", &requests[0].1), "not_found");
    let long = format!(
        r#"{{"session":"s1","mark":"m","title":"{}","body":"","base":"main","draft":true}}"#,
        "x".repeat(crate::limits::PULL_LINE + 1)
    );
    assert_eq!(client.err("pull.create", &long), "bad_request");
}

#[test]
fn files_are_read_only_with_enough_access() {
    let desk = Desk::new();
    desk.change(|app| app.sessions = vec![session("s1")]);
    let (_, mut viewer) = desk.join(Access::Read);
    let (_, mut client) = desk.join(Access::Operate);
    let one = r#"{"session":"s1","path":"a.rs"}"#;
    // 改动在对话里本来就看得到，别的文件不是。
    viewer.ok("changes.list", r#"{"session":"s1"}"#);
    let diff = viewer.ok("changes.diff", one);
    let shown = text(&diff, "diff");
    assert!(shown.len() <= FILE_TEXT && shown.ends_with("+x\n"));
    let cut = diff.get("cut").and_then(Json::as_number);
    assert_eq!(cut, Some((FILE_TEXT / 2 * 3) as f64));
    assert_eq!(viewer.err("file.read", one), "forbidden");
    assert_eq!(text(&client.ok("file.read", one), "why"), "binary");
    let gone = one.replace("s1", "s9");
    for op in ["changes.list", "changes.diff", "file.read"] {
        assert_eq!(client.err(op, &gone), "not_found", "{op}");
    }
    let long = format!(r#"{{"session":"s1","path":"{}"}}"#, "a".repeat(5000));
    assert_eq!(client.err("file.read", &long), "bad_request");
}

#[test]
fn models_and_agents_are_changed_only_with_enough_access() {
    let desk = Desk::new();
    desk.change(|app| app.sessions = vec![session("s1")]);
    let (_, mut viewer) = desk.join(Access::Read);
    let set = r#"{"session":"s1","model":"haiku"}"#;
    let carry = r#"{"session":"s1","agent":"codex"}"#;
    let start = r#"{"project":"p","agent":"claude","text":"x"}"#;
    let options = viewer.ok("session.options", r#"{"session":"s1"}"#);
    assert_eq!(text(&options, "model"), "Opus");
    for (op, args) in [
        ("model.set", set),
        ("session.carry", carry),
        ("session.start", start),
        ("start.options", "{}"),
        ("folder.list", "{}"),
        ("issue.list", r#"{"project":"p"}"#),
        ("issue.get", r#"{"project":"p","issue":"1"}"#),
    ] {
        assert_eq!(viewer.err(op, args), "forbidden", "{op}");
    }
    let (_, mut client) = desk.join(Access::Operate);
    client.ok("model.set", set);
    let listed = client.ok("folder.list", r#"{"path":"p"}"#);
    assert_eq!(text(&listed, "path"), "p");
    let options = client.ok("session.options", r#"{"session":"s1"}"#);
    assert_eq!(text(&options, "model"), "haiku");
    assert_eq!(text(&client.ok("session.carry", carry), "session"), "codex");
    // 会话说不能换过去的，不交给界面线程。
    let other = r#"{"session":"s1","agent":"antigravity"}"#;
    assert_eq!(client.err("session.carry", other), "not_possible");
    for op in ["session.options", "session.carry", "model.set"] {
        let gone = r#"{"session":"s9","agent":"codex","model":"x"}"#;
        assert_eq!(client.err(op, gone), "not_found", "{op}");
    }
}

/// 连接线程可能赶在通知以前自己发现设备没了：不管谁先，都要告诉 App 是撤销了。
#[test]
fn a_revoked_device_is_always_told_why() {
    let desk = with_talk(1);
    for round in 0..150 {
        let (_, mut client) = desk.join(Access::Operate);
        // 一半时候它正忙着读请求，一半时候忙着看变化。
        if round % 2 == 0 {
            for at in 0..20 {
                client.send(&format!("p{at}"), "ping", "{}");
            }
        }
        desk.run(|server, fake| {
            fake.talk("s1").say("变化");
            fake.publish(server);
            let id = server.devices()[0].id.clone();
            server.revoke(&id).unwrap();
        });
        let told = loop {
            match client.next() {
                Ok(message) if text(&message, "event") == "bye" => {
                    break text(message.get("data").unwrap(), "reason") == "revoked";
                }
                Ok(message) if message.get("error").is_some() => {
                    break code(&message) == "not_paired";
                }
                Ok(_) => {}
                Err(Closed) => break false,
            }
        };
        assert!(told, "第 {round} 次没说原因");
    }
}

#[test]
fn the_computer_remembers_how_and_when_a_device_was_here() {
    let desk = with_talk(0);
    let (_, mut client) = desk.pair(Access::Read);
    let device = |desk: &Desk| desk.run(|server, _| server.devices().remove(0));
    // App 未声明连的是哪个地址，来源又是回环：不乱写。
    client.hello();
    assert_eq!(device(&desk).via, None);
    let args = r#"{"protocol":3,"app":"test","address":"100.101.2.3:27866"}"#;
    client.ok("hello", args);
    let now = device(&desk);
    assert_eq!((now.online, now.via), (true, Some(Via::Tailscale)));
    assert!(now.seen.unwrap() >= now.paired);
    client.drop_line();
    let gone = loop {
        let device = device(&desk);
        if !device.online {
            break device;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!(gone.via, None);
    // 停止时存下最后的时间。
    let storage = desk.storage.clone();
    desk.stop(Reason::Quit);
    let saved = crate::hub::lock(&storage.devices).clone().unwrap();
    let saved = crate::device::read_devices(&saved).unwrap();
    assert!(gone.seen >= now.seen);
    assert_eq!(saved[0].seen, gone.seen);
}
