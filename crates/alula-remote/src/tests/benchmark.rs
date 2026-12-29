//! 手动运行的通信基准。用同一台电脑的回环连接，排除配对、握手和会话构造。

use std::hint::black_box;
use std::time::Instant;

use super::desk::{Desk, session};
use super::replica::{Replica, items};
use crate::Access;
use winc_config::Json;

fn measure<T>(label: &str, mut run: impl FnMut() -> T) {
    const N: usize = 200;
    for _ in 0..10 {
        black_box(run());
    }
    let mut times = Vec::with_capacity(N);
    for _ in 0..N {
        let start = Instant::now();
        black_box(run());
        times.push(start.elapsed());
    }
    times.sort_unstable();
    println!(
        "{label}: n={N} p50={:?} p95={:?}",
        times[N / 2 - 1],
        times[N * 95 / 100 - 1]
    );
}

#[test]
#[ignore = "本机性能基准，单独运行以避免其他测试干扰"]
fn session_roundtrip() {
    let desk = Desk::new();
    desk.change(|fake| {
        fake.sessions = vec![session("s1")];
        for _ in 0..32 {
            fake.talk("s1").say("abc你\n".repeat(512));
        }
    });
    let (_, mut client) = desk.join(Access::Read);
    let full = r#"{"session":"s1"}"#;
    let data = client.ok("session.open", full);
    let mut app = Replica::default();
    assert!(app.merge(&data));
    let current = app.args("s1");
    desk.change(|fake| fake.talk("s1").say("新增消息"));
    let mut latest = Replica::default();
    assert!(latest.merge(&client.ok("session.open", full)));
    let unchanged = latest.args("s1");
    for (name, args, count) in [
        ("full", full, 33),
        ("delta", current.as_str(), 1),
        ("unchanged", unchanged.as_str(), 0),
    ] {
        let response = client.ok("session.open", args);
        assert_eq!(items(&response, "entries").len(), count);
        assert_eq!(response.get("reset"), Some(&Json::Bool(count == 33)));
        let json = response.compact();
        println!("{name}: data={} bytes", json.len());
        measure("JSON compact", || response.compact());
        measure("JSON parse", || Json::parse(&json).unwrap());
        measure("session.open RTT", || client.ok("session.open", args));
    }
}
