//! 随消息发图片：分块传、断线接着传、只发一次，没发出去的不留下文件。

use data_encoding::BASE64;
use winc_config::Json;

use super::client::{Client, code, text};
use super::desk::{Desk, session};
use crate::hub::lock;
use crate::images::tiny_jpeg;
use crate::*;

const WITH: &str = r#"{"session":"s1","text":"看图","when":"queue","images":["a"]}"#;

fn desk() -> Desk {
    let desk = Desk::new();
    desk.change(|fake| fake.sessions = vec![session("s1")]);
    desk
}

fn chunk(image: &str, whole: &[u8], at: usize, end: usize) -> String {
    let data = BASE64.encode(&whole[at..end]);
    let size = whole.len();
    format!(r#"{{"image":"{image}","size":{size},"at":{at},"data":"{data}"}}"#)
}

fn put(client: &mut Client, image: &str) {
    let whole = tiny_jpeg(4, 3);
    client.ok("image.put", &chunk(image, &whole, 0, whole.len()));
}

fn have(json: &Json) -> Option<f64> {
    json.get("have").and_then(Json::as_number)
}

/// 存着几张图片。
fn stored(desk: &Desk) -> usize {
    lock(&desk.storage.images).0.len()
}

#[test]
fn an_image_goes_on_after_a_break_and_is_sent_once() {
    let desk = desk();
    let (me, mut client) = desk.pair(Access::Operate);
    let limits = client.hello().get("images").cloned().unwrap();
    assert_eq!(limits.get("count").and_then(Json::as_number), Some(6.0));

    let whole = tiny_jpeg(40, 30);
    client.ok("image.put", &chunk("a", &whole, 0, 12));
    // 没传完：什么都不发，也不记结果。
    client.send("m", "message.send", WITH);
    assert_eq!(code(&client.answer("m").unwrap()), "image_missing");
    client.drop_line();

    let mut client = desk.back(&me);
    let known = client.ok("image.put", &chunk("a", &whole, 0, 12));
    assert_eq!(have(&known), Some(12.0));
    client.ok("image.put", &chunk("a", &whole, 12, whole.len()));
    client.send("m", "message.send", WITH);
    let first = client.answer("m").unwrap();
    assert_eq!(text(first.get("data").unwrap(), "as"), "sent");
    // 图片已经用掉了，重发的还是得到上次的结果。
    client.send("m", "message.send", WITH);
    assert_eq!(client.answer("m").unwrap(), first);
    assert_eq!(desk.done().len(), 1);
    let files = desk.run(|_, fake| fake.images.clone());
    assert_eq!(lock(&desk.storage.images).0[&files[0]], whole);
    assert_eq!((files.len(), stored(&desk)), (1, 1));
}

#[test]
fn a_message_that_is_not_sent_leaves_no_files() {
    let desk = desk();
    let (_, mut client) = desk.join(Access::Operate);
    desk.run(|_, fake| fake.refuse = true);
    put(&mut client, "a");
    assert_eq!(client.err("message.send", WITH), "failed");
    assert_eq!((stored(&desk), lock(&desk.storage.images).1), (0, 1));

    // 一张也没存下。
    put(&mut client, "a");
    *lock(&desk.storage.broken) = true;
    assert_eq!(client.err("message.send", WITH), "failed");
    *lock(&desk.storage.broken) = false;
    assert_eq!(desk.done().len(), 1);

    // 等界面线程处理时没了权限。
    put(&mut client, "a");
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
        client.send("q", "message.send", WITH);
        client.ok("ping", "{}");
        assert_eq!(stored(desk), 1);
        busy.send(()).unwrap();
    });
    assert_eq!(code(&client.answer("q").unwrap()), "forbidden");
    desk.until(|_, _| true);
    assert_eq!(stored(&desk), 0);
    // 只能看的设备传不了。
    let whole = tiny_jpeg(4, 3);
    assert_eq!(
        client.err("image.put", &chunk("b", &whole, 0, 4)),
        "forbidden"
    );
}

#[test]
fn a_new_chat_takes_images_with_its_first_message() {
    const START: &str = r#"{"project":"p","agent":"claude","text":"看图","images":["a"]}"#;
    let desk = desk();
    let (_, mut client) = desk.join(Access::Operate);
    assert_eq!(client.err("session.start", START), "image_missing");
    assert!(desk.done().is_empty(), "图片没传完，什么都不建");

    desk.run(|_, fake| fake.refuse = true);
    put(&mut client, "a");
    assert_eq!(client.err("session.start", START), "failed");
    assert_eq!((stored(&desk), lock(&desk.storage.images).1), (0, 1));

    desk.run(|_, fake| fake.refuse = false);
    put(&mut client, "a");
    client.ok("session.start", START);
    let files = desk.run(|_, fake| fake.images.clone());
    assert_eq!((files.len(), stored(&desk)), (1, 1));
    assert_eq!(lock(&desk.storage.images).0[&files[0]], tiny_jpeg(4, 3));
}

#[test]
fn devices_do_not_share_images_and_other_files_are_refused() {
    let desk = desk();
    let (_, mut one) = desk.join(Access::Operate);
    let (_, mut two) = desk.join(Access::Operate);
    put(&mut one, "a");
    assert_eq!(two.err("message.send", WITH), "image_missing");
    let text = b"#!/bin/sh";
    let args = chunk("../../x.sh", text, 0, text.len());
    assert_eq!(two.err("image.put", &args), "bad_request");
    // 连接还在，消息照样能发。
    one.ok("message.send", WITH);
    assert_eq!(stored(&desk), 1);
}
