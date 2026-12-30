//! 不该让进来的进不来，不该说的不说。

use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tungstenite::Message;

use super::client::{Client, Closed, dial, receive, send, text, upgrade};
use super::desk::{Desk, Memory, command_card, entry, options, quick, session};
use crate::device::{Paired, clean_name, read_devices, write_devices};
use crate::hub::{Timing, lock};
use crate::limits::*;
use crate::noise::{Identity, PublicKey};
use crate::pairing::Pairing;
use crate::server::allowed;
use crate::*;

const SHORT: Duration = Duration::from_millis(50);

#[test]
fn only_nearby_addresses_may_connect() {
    let check = |ip: &str| allowed(ip.parse::<IpAddr>().unwrap());
    for ip in [
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.1",
        "172.31.255.255",
        "192.168.1.2",
        "169.254.1.1",
        "100.64.0.1",
        "100.127.255.255",
        "::1",
        "fd7a:115c:a1e0::1",
        "fc00::1",
        "fe80::1",
        "febf::1",
        "::ffff:192.168.1.2",
    ] {
        assert!(check(ip), "{ip}");
    }
    for ip in [
        "8.8.8.8",
        "172.15.0.1",
        "172.32.0.1",
        "192.169.0.1",
        "100.63.255.255",
        "100.128.0.1",
        "0.0.0.0",
        "2001:db8::1",
        "2400:3200::1",
        "fec0::1",
        "::ffff:8.8.8.8",
        "::",
    ] {
        assert!(!check(ip), "{ip}");
    }
}

#[test]
fn web_pages_and_other_paths_are_refused() {
    let desk = Desk::new();
    let mut page = upgrade(desk.port, "/v3");
    let headers = page.headers_mut();
    headers.insert("origin", "http://127.0.0.1".parse().unwrap());
    assert!(dial(desk.port, page).is_none());
    // 说是「没有来源」的也是网页。
    let mut page = upgrade(desk.port, "/v3");
    page.headers_mut().insert("origin", "null".parse().unwrap());
    assert!(dial(desk.port, page).is_none());
    // 域名解析到这台电脑的网页：两个头相同，但不是 IP。
    let name = format!("evil.example:{}", desk.port);
    let mut page = upgrade(desk.port, "/v3");
    page.headers_mut().insert("host", name.parse().unwrap());
    let origin = format!("http://{name}").parse().unwrap();
    page.headers_mut().insert("origin", origin);
    assert!(dial(desk.port, page).is_none());
    assert!(dial(desk.port, upgrade(desk.port, "/v2")).is_none());
    assert!(dial(desk.port, upgrade(desk.port, "/v2/files")).is_none());
    assert!(dial(desk.port, upgrade(desk.port, "/v3")).is_some());
}

#[test]
fn a_computer_without_transfers_offers_nothing() {
    let desk = Desk::new();
    let (_, mut client) = desk.pair(Access::FullAuto);
    assert!(client.hello_with_transfer().get("transfer").is_none());
    assert_eq!(client.err("transfer.list", "{}"), "unknown_op");
    assert_eq!(client.err("transfer.later", "{}"), "unknown_op");
    assert!(dial(desk.port, upgrade(desk.port, "/v3/files")).is_none());
}

#[test]
fn android_apps_send_the_address_they_dial_as_the_origin() {
    let desk = Desk::new();
    let own: tungstenite::http::HeaderValue =
        format!("http://127.0.0.1:{}", desk.port).parse().unwrap();
    let mut app = upgrade(desk.port, "/v3");
    app.headers_mut().insert("origin", own.clone());
    assert!(dial(desk.port, app).is_some());
    // 多带一个就说不清是谁了。
    let mut page = upgrade(desk.port, "/v3");
    page.headers_mut().insert("origin", own);
    let other = "http://evil.example".parse().unwrap();
    page.headers_mut().append("origin", other);
    assert!(dial(desk.port, page).is_none());
}

#[test]
fn strangers_get_nothing() {
    let desk = Desk::new();
    desk.change(|fake| fake.sessions = vec![session("s1")]);
    for (op, args) in [
        ("hello", r#"{"protocol":3}"#),
        ("ping", "{}"),
        ("session.open", r#"{"session":"s1"}"#),
        (
            "message.send",
            r#"{"session":"s1","text":"x","when":"now"}"#,
        ),
        ("future.op", "{}"),
        ("turn.stop", "{}"),
    ] {
        let mut client = desk.dial(&Identity::generate().unwrap());
        let reply = client.ask(op, args).unwrap();
        assert_eq!(super::client::code(&reply), "not_paired", "{op}");
        assert_eq!(client.next(), Err(Closed));
        assert!(client.events.is_empty());
    }
    // 不知道电脑的公钥，连握手都过不去。
    let mut ws = dial(desk.port, upgrade(desk.port, "/v3")).unwrap();
    send(&mut ws, vec![7; 96]);
    assert_eq!(receive(&mut ws), Err(Closed));
    assert!(desk.done().is_empty());
}

#[test]
fn a_replayed_handshake_does_nothing() {
    let desk = Desk::new();
    let (me, client) = desk.join(Access::FullAuto);
    client.drop_line();
    // 录下一次完整的连接：握手的第一条，和随后加密的 `hello`。
    let (mut client, first) = Client::dial(desk.port, &me, &desk.key);
    let hello = r#"{"t":"req","id":"h","op":"hello","args":{"protocol":3}}"#;
    let (sealed, _) = client.channel.seal(hello.as_bytes(), 0).unwrap();
    send(&mut client.ws, sealed.clone());
    client.answer("h").unwrap();

    let mut replay = dial(desk.port, upgrade(desk.port, "/v3")).unwrap();
    send(&mut replay, first);
    // 会回握手的第二条，但用的是新的临时密钥。
    assert!(receive(&mut replay).is_ok());
    client.ok("ping", "{}");
    send(&mut replay, sealed);
    assert_eq!(receive(&mut replay), Err(Closed));
    // 真的那个没有被顶掉。
    client.ok("ping", "{}");
}

#[test]
fn segments_must_come_whole_and_in_order() {
    let desk = Desk::new();
    desk.change(|fake| fake.sessions = vec![session("s1")]);
    let (me, mut client) = desk.join(Access::Operate);
    let long = |id: &str, len: usize| {
        let head = format!(r#"{{"t":"req","id":"{id}","op":"ping","args":{{"x":""#);
        format!("{head}{}\"}}}}", "长".repeat((len - head.len() - 3) / 3))
    };
    // 一条接近上限的、一条在汉字中间断开的。
    client.send_split(&long("a", APP_MESSAGE), SEGMENT_BODY);
    client.answer("a").unwrap();
    client.send_split(&long("b", 500), 7);
    client.answer("b").unwrap();

    let broken = |what: &str, send_it: &dyn Fn(&mut Client)| {
        let mut client = desk.back(&me);
        send_it(&mut client);
        assert_eq!(client.next(), Err(Closed), "{what}");
    };
    broken("超过上限", &|c| {
        c.send_split(&long("c", APP_MESSAGE + 4), SEGMENT_BODY)
    });
    broken("乱序", &|c| {
        let json = long("d", 500);
        let (one, next) = c.channel.seal_some(json.as_bytes(), 0, 300).unwrap();
        let (two, _) = c
            .channel
            .seal_some(json.as_bytes(), next.unwrap(), 300)
            .unwrap();
        send(&mut c.ws, two);
        send(&mut c.ws, one);
    });
    broken("少了一段", &|c| {
        c.channel.seal(b"{}", 0).unwrap();
        c.send("e", "ping", "{}");
    });
    broken("改过", &|c| {
        let (mut sealed, _) = c.channel.seal(b"{}", 0).unwrap();
        sealed[0] ^= 1;
        send(&mut c.ws, sealed);
    });
    broken("不是 JSON", &|c| c.send_split("你好", SEGMENT_BODY));
    broken("文本消息", &|c| c.ws.send(Message::text("{}")).unwrap());
    broken("太长的 WebSocket 消息", &|c| {
        send(&mut c.ws, vec![0; NOISE_MESSAGE + 1])
    });

    // 没配对的上限小得多。
    let mut stranger = desk.dial(&Identity::generate().unwrap());
    stranger.send_split(&long("f", UNPAIRED_MESSAGE + 4), SEGMENT_BODY);
    assert_eq!(stranger.next(), Err(Closed));
    // 不是请求的、没有编号的忽略，不断开。
    let mut client = desk.back(&me);
    client.send_split(r#"{"t":"future","id":"x"}"#, SEGMENT_BODY);
    client.send_split(r#"{"t":"req","op":"ping"}"#, SEGMENT_BODY);
    client.ok("ping", "{}");
}

#[test]
fn a_secret_works_once_and_not_forever() {
    let desk = Desk::new();
    let secret = desk.secret(Access::Read);
    let args = |secret: &str| format!(r#"{{"secret":"{secret}","name":"a","platform":"ios"}}"#);
    let me = Identity::generate().unwrap();
    let mut client = desk.dial(&me);
    assert_eq!(
        client.err("pair", &args("AAAAAAAAAAAAAAAAAAAAAA")),
        "pair_failed"
    );
    assert_eq!(client.err("pair", &args("")), "pair_failed");
    // 没存下的不算配上，密码还能用。
    *lock(&desk.storage.broken) = true;
    assert_eq!(client.err("pair", &args(&secret)), "failed");
    *lock(&desk.storage.broken) = false;
    client.ok("pair", &args(&secret));
    assert!(desk.run(|server, _| server.pairing().is_none()));
    // 没收到答复时会再发一次。
    client.ok("pair", &args(&secret));
    let mut other = desk.dial(&Identity::generate().unwrap());
    assert_eq!(other.err("pair", &args(&secret)), "pair_failed");
    assert_eq!(desk.run(|server, _| server.devices().len()), 1);

    // 关掉窗口、开新的，旧的都作废。
    let old = desk.secret(Access::Read);
    let new = desk.secret(Access::Read);
    assert_eq!(other.err("pair", &args(&old)), "pair_failed");
    desk.run(|server, _| server.cancel_pairing());
    assert_eq!(other.err("pair", &args(&new)), "pair_failed");

    // 输错 5 次作废，换一个连接也不行；这个连接也断开。
    let secret = desk.secret(Access::Read);
    let mut guess = desk.dial(&Identity::generate().unwrap());
    for _ in 0..PAIRING_TRIES {
        assert_eq!(guess.err("pair", &args(&old)), "pair_failed");
    }
    assert_eq!(guess.next(), Err(Closed));
    let mut late = desk.dial(&Identity::generate().unwrap());
    assert_eq!(late.err("pair", &args(&secret)), "pair_failed");
}

#[test]
fn a_secret_expires() {
    let now = Instant::now();
    let mut pairing = Pairing::new([3; SECRET_LEN], Access::Read, now);
    let last = now + PAIRING_TTL - Duration::from_secs(1);
    assert!(pairing.remaining(last).is_some());
    assert!(!pairing.check(Some(&[3; SECRET_LEN]), now + PAIRING_TTL));
    assert!(pairing.check(Some(&[3; SECRET_LEN]), last));
    assert!(pairing.remaining(now + PAIRING_TTL).is_none());
}

#[test]
fn the_link_is_what_the_spec_says() {
    let pairing = Pairing::new([0; SECRET_LEN], Access::Read, Instant::now());
    let mut addresses = vec!["192.168.1.2:27866".to_owned(), "[fe80::1]:27866".to_owned()];
    let link = pairing.link(&[255; 32], &addresses);
    assert_eq!(
        link.as_str(),
        "alula://pair?v=3&k=__________________________________________8\
         &s=AAAAAAAAAAAAAAAAAAAAAA&a=192.168.1.2:27866,%5Bfe80::1%5D:27866"
    );
    addresses.resize(20, "a&b".to_owned());
    let link = pairing.link(&[255; 32], &addresses);
    assert_eq!(
        link.as_str()
            .split("&a=")
            .nth(1)
            .unwrap()
            .split(',')
            .count(),
        8
    );
    assert!(link.as_str().ends_with("a%26b"));
}

#[test]
fn debug_output_keeps_secrets() {
    let desk = Desk::new();
    let secret = "机密内容";
    let key = Identity::generate().unwrap();
    let shown = desk.run(move |server, _| {
        let link = server
            .begin_pairing(&[secret.to_owned()], Access::Read)
            .unwrap();
        format!("{link:?} {server:?}")
    });
    assert!(!shown.contains("alula://"), "{shown}");
    let private = format!("{:?}", key.private());
    let shown = format!("{key:?}");
    assert!(!shown.contains(&private[1..20]), "{shown}");

    let mut one = session("s1");
    one.title = secret.to_owned();
    one.cards = vec![command_card("c1", secret)];
    one.queue = vec![Queued {
        text: secret.to_owned(),
        sent: None,
        images: 0,
    }];
    let choice = Choice {
        options: vec![],
        text: secret.to_owned(),
    };
    let decide = Answer::Decide {
        decision: Decision::Deny,
        feedback: Some(secret.to_owned()),
    };
    let calls = [
        Call::Send {
            session: "s1".to_owned(),
            text: secret.to_owned(),
            now: true,
            sent: "id".to_owned(),
            images: Vec::new(),
        },
        Call::Answer {
            session: "s1".to_owned(),
            card: "c1".to_owned(),
            answer: decide.clone(),
        },
    ];
    let answers = [Answer::Choices(vec![choice.clone()]), decide];
    let said = entry(EntryKind::User, secret);
    for shown in [
        format!("{one:?} {:?} {:?}", one.cards, one.queue),
        format!("{:?}", one.cards[0].what),
        format!("{calls:?} {answers:?} {choice:?} {said:?}"),
    ] {
        assert!(!shown.contains(secret), "{shown}");
        assert!(!shown.contains("feedback"), "{shown}");
    }
}

#[test]
fn devices_are_saved_and_damage_is_not_ignored() {
    let device = Paired {
        key: [9; 32],
        name: "引号\"".to_owned(),
        platform: "ios".to_owned(),
        access: Access::FullAuto,
        paired: 1_798_012_800_000,
        seen: Some(1_798_012_860_000),
        muted: ["claude:1".to_owned()].into(),
    };
    let saved = write_devices(&[device]);
    let back = read_devices(&saved).unwrap();
    assert_eq!(write_devices(&back), saved);
    // 以前的版本没有最近在线的时间。
    let old = saved.replace(r#","seen":1798012860000"#, "");
    assert_ne!(old, saved);
    assert_eq!(read_devices(&old).unwrap()[0].seen, None);
    assert!(read_devices("{}").is_err() && read_devices(&saved[1..]).is_err());

    let start = |storage: Memory| {
        Server::start_with(options(), Arc::new(storage), Box::new(|| {}), quick())
    };
    // 读不懂时不启动，也不换成新的。
    let bad_key = Memory::default();
    *lock(&bad_key.key) = Some(vec![1; 31]);
    assert!(start(bad_key).is_err());
    let bad_list = Memory::default();
    *lock(&bad_list.devices) = Some("oops".to_owned());
    assert!(start(bad_list).is_err());

    assert_eq!(clean_name(" 我的\n\u{202e}平板 "), "我的平板");
    assert_eq!(clean_name(&"长".repeat(500)).chars().count(), NAME_CHARS);
}

fn timing(change: impl FnOnce(&mut Timing)) -> Desk {
    let mut timing = quick();
    change(&mut timing);
    Desk::with(Arc::default(), timing)
}

/// 要先做完一两步才等超时的：留够时间，机器忙的时候也做得完。
const ROOMY: Duration = Duration::from_secs(2);

#[test]
fn connections_that_never_start_are_dropped() {
    // 什么都不说。
    let desk = timing(|t| t.handshake = SHORT);
    let mut quiet = TcpStream::connect(("127.0.0.1", desk.port)).unwrap();
    quiet
        .set_read_timeout(Some(super::client::PATIENCE))
        .unwrap();
    let read = std::io::Read::read(&mut quiet, &mut [0; 8]);
    assert!(!matches!(&read, Ok(n) if *n > 0));
    let waited = [std::io::ErrorKind::WouldBlock, std::io::ErrorKind::TimedOut];
    assert!(!matches!(&read, Err(e) if waited.contains(&e.kind())));
}

#[test]
fn connections_that_stop_halfway_are_dropped() {
    let desk = timing(|t| t.handshake = ROOMY);
    // 升级了不握手、握手了不说话。
    let mut upgraded = dial(desk.port, upgrade(desk.port, "/v3")).unwrap();
    let mut shaken = desk.dial(&Identity::generate().unwrap());
    assert_eq!(receive(&mut upgraded), Err(Closed));
    assert_eq!(shaken.next(), Err(Closed));
}

#[test]
fn silent_devices_are_dropped() {
    let desk = timing(|t| t.idle = ROOMY);
    let (_, mut client) = desk.join(Access::Read);
    assert_eq!(client.bye(), "", "不是电脑要断开的，不说原因");
}

#[test]
fn strangers_cannot_stay() {
    let desk = timing(|t| t.unpaired = ROOMY);
    let mut stranger = desk.dial(&Identity::generate().unwrap());
    let args = r#"{"secret":"","name":"a","platform":"ios"}"#;
    assert_eq!(stranger.err("pair", args), "pair_failed");
    assert_eq!(stranger.next(), Err(Closed));
}

#[test]
fn too_many_waiting_connections_are_refused() {
    let desk = Desk::new();
    let (me, _client) = desk.join(Access::Read);
    let mut waiting: Vec<_> = (0..MAX_WAITING_PER_IP)
        .map(|_| desk.dial(&Identity::generate().unwrap()))
        .collect();
    let refused = || {
        let stream = TcpStream::connect(("127.0.0.1", desk.port)).unwrap();
        tungstenite::client(upgrade(desk.port, "/v3"), stream).is_err()
    };
    assert!(refused());
    // 让出一个位置就又能连。
    waiting.pop().unwrap().drop_line();
    let start = Instant::now();
    while refused() {
        assert!(start.elapsed() < super::client::PATIENCE);
    }
    drop(me);
}

#[test]
fn a_taken_port_is_an_error() {
    let taken = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let mut options = options();
    options.port = taken.local_addr().unwrap().port();
    let started = Server::start(options, Arc::<Memory>::default(), || {});
    assert_eq!(started.unwrap_err().kind(), std::io::ErrorKind::AddrInUse);
}

#[test]
fn stopping_says_why_and_leaves_no_threads() {
    let storage = Arc::<Memory>::default();
    let desk = Desk::with(storage.clone(), quick());
    desk.change(|fake| fake.sessions = vec![session("s1")]);
    let (_, mut client) = desk.join(Access::Read);
    let mut waiting = desk.dial(&Identity::generate().unwrap());
    let idle = TcpStream::connect(("127.0.0.1", desk.port)).unwrap();
    let port = desk.port;
    desk.stop(Reason::Disabled);
    // 每个线程都拿着共用的状态，状态又拿着存储：只剩测试自己这一份，说明线程都结束了。
    assert_eq!(Arc::strong_count(&storage), 1);
    assert_eq!(client.bye(), "disabled");
    assert_eq!(waiting.next(), Err(Closed));
    assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());
    drop(idle);
}

#[test]
fn stopping_does_not_wait_for_a_stuck_device() {
    let storage = Arc::<Memory>::default();
    let mut limits = quick();
    limits.close = SHORT;
    let desk = Desk::with(storage.clone(), limits);
    desk.change(|fake| {
        fake.sessions = vec![session("s1")];
        for _ in 0..15 {
            fake.talk("s1").say("x".repeat(ENTRY_TEXT));
        }
    });
    let (_, mut stuck) = desk.join(Access::Read);
    // 要了很多，一直不收：写不出去。
    for n in 0..30 {
        stuck.send(&n.to_string(), "session.open", r#"{"session":"s1"}"#);
    }
    desk.until(|server, _| server.devices()[0].online);
    desk.stop(Reason::Quit);
    assert_eq!(Arc::strong_count(&storage), 1);
}

#[test]
fn hello_picks_a_version_and_comes_first() {
    let desk = Desk::new();
    let (_, mut client) = desk.pair(Access::Read);
    assert_eq!(client.err("ping", "{}"), "bad_request");
    let old = client.ask("hello", r#"{"protocol":2}"#).unwrap();
    let error = old.get("error").unwrap();
    assert_eq!(text(error, "code"), "unsupported_version");
    assert_eq!(super::replica::number(error, "min"), Some(3));
    assert_eq!(super::replica::number(error, "max"), Some(3));
    assert_eq!(
        client.err("hello", r#"{"protocol":9}"#),
        "unsupported_version"
    );
    let current = client.ok("hello", r#"{"protocol":3}"#);
    assert_eq!(super::replica::number(&current, "protocol"), Some(3));
}

#[test]
fn keys_come_from_the_private_key() {
    // RFC 7748 第 6.1 节的例子。
    let hex = |text: &str| -> PublicKey {
        let bytes = data_encoding::HEXLOWER.decode(text.as_bytes());
        bytes.unwrap().try_into().unwrap()
    };
    let private = hex("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb");
    let public = hex("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f");
    let known = Identity::from_private(&private).unwrap();
    assert_eq!((known.private(), known.public), (&private[..], public));
    assert_ne!(known.public, Identity::generate().unwrap().public);
}

#[test]
fn devices_in_the_background_may_be_silent_for_longer() {
    let desk = timing(|t| t.idle = ROOMY);
    let (_, mut client) = desk.join(Access::Read);
    client.ok("ping", r#"{"background":true}"#);
    std::thread::sleep(ROOMY * 2);
    // 还连着。不带 `background` 的又按平时的算。
    client.ok("ping", "{}");
    assert_eq!(client.bye(), "");
}
